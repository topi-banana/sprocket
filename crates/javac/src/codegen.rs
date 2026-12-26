use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::generic::{
    ClassGeneric, GType, MethodGeneric, parse_class_signature, parse_field_signature,
    parse_method_signature, parse_type_signature,
};
use crate::model::{
    ACC_PRIVATE, ACC_STATIC, AccessorInfo, AccessorKind, AssignOp, BinOp, Block, ClassDecl,
    ConstValue, Expr, InitItem, JType, MethodDecl, Stmt, SwitchCaseDecl, UnaryOp,
    jtype_from_descriptor, jtypes_from_descriptor, resolve_type_name,
};
use crate::pool::ConstantPool;
use crate::program::{FieldInfo, MethodInfo, Program, assignable_with_boxing, is_subtype};

/// Verification type used for stack maps and stack tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VType {
    Top,
    Int,
    Float,
    Double,
    Long,
    Null,
    UninitializedThis,
    Uninitialized(u16),
    Object(String),
}

impl VType {
    pub(crate) fn from_jtype(ty: &JType) -> Self {
        match ty {
            JType::Void => Self::Top,
            JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => Self::Int,
            JType::Long => Self::Long,
            JType::Float => Self::Float,
            JType::Double => Self::Double,
            JType::Null => Self::Null,
            JType::Object(name) => Self::Object(name.clone()),
            JType::Array(_) => Self::Object(ty.descriptor()),
        }
    }

    pub(crate) const fn slots(&self) -> u16 {
        match self {
            Self::Long | Self::Double => 2,
            _ => 1,
        }
    }
}

fn vtype_to_jtype(ty: &VType) -> JType {
    match ty {
        VType::Object(name) => {
            if name.starts_with('[') {
                jtype_from_descriptor(name)
            } else {
                JType::Object(name.clone())
            }
        }
        VType::Int => JType::Int,
        VType::Long => JType::Long,
        VType::Float => JType::Float,
        VType::Double => JType::Double,
        VType::Null => JType::Null,
        VType::UninitializedThis | VType::Uninitialized(_) | VType::Top => {
            JType::Object("java/lang/Object".into())
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StackMapFrame {
    pub offset: u16,
    pub locals: Vec<VType>,
    pub stack: Vec<VType>,
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledLocalVar {
    pub name: String,
    pub descriptor: String,
    pub start: u16,
    pub length: u16,
    pub slot: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BootstrapMethod {
    StringConcat { recipe: String },
    TypeSwitch { args: alloc::vec::Vec<String> },
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledMethod {
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    pub line_table: Vec<(u16, u16)>,
    pub local_vars: Vec<CompiledLocalVar>,
    pub frames: Vec<StackMapFrame>,
    pub param_names: Vec<String>,
    pub initial_locals: Vec<VType>,
    pub signature: Option<String>,
    pub throws: Vec<String>,
    pub annotations: Vec<crate::model::AnnotationDecl>,
    pub invisible_annotations: Vec<crate::model::AnnotationDecl>,
    pub deprecated: bool,
    pub annotation_default: Option<crate::model::AnnotationValue>,
    pub param_synthetic: Vec<bool>,
    pub param_synthetic_flags: Vec<u16>,
    pub param_flags: Vec<u16>,
    pub param_annotations: Vec<Vec<crate::model::AnnotationDecl>>,
    pub param_invisible_annotations: Vec<Vec<crate::model::AnnotationDecl>>,
    pub exception_table: Vec<(u16, u16, u16, u16)>,
}

#[derive(Debug, Clone)]
struct LocalVarInfo {
    name: String,
    ty: JType,
    gty: GType,
    slot: u16,
    start: u32,
    end: Option<u32>,
    const_value: Option<ConstValue>,
    is_constant: bool,
}

#[derive(Debug, Clone)]
struct LabelInfo {
    offset: Option<u32>,
    frame_stack: Option<Vec<VType>>,
    expected_stack: Option<Vec<VType>>,
    frame_defined: Option<Vec<bool>>,
    expected_defined: Option<Vec<bool>>,
    referenced: bool,
    frame_needed: bool,
}

#[derive(Debug, Clone)]
struct CallGenericInfo {
    return_gtype: GType,
    param_gtypes: Vec<GType>,
    bounds: BTreeMap<String, GType>,
    return_erased: JType,
}

#[derive(Debug, Clone)]
struct Fixup {
    position: usize,
    branch_pc: u32,
    label: usize,
    break_goto: bool,
    switch_break: bool,
    chain_follow: bool,
    no_chain: bool,
}

#[derive(Debug, Clone)]
struct SwitchFixup {
    position: usize,
    switch_pc: u32,
    label: usize,
}

struct LoopContext {
    break_label: usize,
    continue_label: Option<usize>,
    finalizer_depth: usize,
    scope_depth: usize,
    is_switch: bool,
}

#[derive(Debug, Clone)]
enum FinalizerKind {
    Empty,
    Block(Block),
    TwrClose {
        ty: JType,
        slot: u16,
        needs_null_check: bool,
        line: u32,
    },
}

#[derive(Debug, Clone)]
struct FinalizerFrame {
    kind: FinalizerKind,
    gaps: Vec<u32>,
}

#[derive(Debug, Clone)]
struct PendingHandler {
    start: u32,
    end: u32,
    handler: usize,
    catch_index: u16,
}

fn jdk_method_info(sig: &'static crate::jdk_table::MethodSig, owner: &str) -> MethodInfo {
    let params = jtypes_from_descriptor(sig.params);
    let return_ty = jtype_from_descriptor(sig.ret);
    let mut flags = 0u16;
    if sig.is_static {
        flags |= ACC_STATIC;
    }
    if sig.is_interface {
        flags |= crate::model::ACC_INTERFACE;
    }
    if sig.is_varargs {
        flags |= crate::model::ACC_VARARGS;
    }
    MethodInfo {
        owner: owner.to_string(),
        name: sig.name.to_string(),
        descriptor: format!("({}){}", sig.params, sig.ret),
        flags,
        return_ty,
        params,
        varargs_generic: sig.is_varargs && sig.is_generic,
        is_constructor: sig.name == "<init>",
    }
}

fn method_candidates(program: &Program, start: &str, name: &str) -> Vec<MethodInfo> {
    let mut result: Vec<MethodInfo> = Vec::new();
    let mut visited: Vec<String> = Vec::new();
    let mut stack: Vec<String> = alloc::vec![start.to_string()];
    let constructor = name == "<init>";
    while let Some(current) = stack.pop() {
        if visited.iter().any(|entry| entry == &current) {
            continue;
        }
        visited.push(current.clone());
        let is_start = current == start;
        if let Some(class) = program.class_by_internal(&current) {
            for method in &class.methods {
                if method.name != name {
                    continue;
                }
                if !constructor && !is_start && method.flags & ACC_STATIC != 0 {
                    continue;
                }
                if !constructor
                    && result
                        .iter()
                        .any(|existing| existing.descriptor == method.descriptor)
                {
                    continue;
                }
                result.push(MethodInfo {
                    owner: class.internal_name.clone(),
                    name: method.name.clone(),
                    descriptor: method.descriptor.clone(),
                    flags: method.flags,
                    return_ty: method.return_ty.clone(),
                    params: method.params.iter().map(|param| param.ty.clone()).collect(),
                    varargs_generic: false,
                    is_constructor: method.is_constructor,
                });
            }
            if !constructor {
                for interface in class.interfaces.iter().rev() {
                    stack.push(interface.clone());
                }
                stack.push(class.super_name.clone());
            }
        } else if let Some(info) = crate::jdk_lookup::class_info(&current) {
            for sig in crate::jdk_lookup::methods_named(&current, name) {
                if !constructor && !is_start && sig.is_static {
                    continue;
                }
                let info = jdk_method_info(sig, &current);
                if !constructor
                    && result
                        .iter()
                        .any(|existing| existing.descriptor == info.descriptor)
                {
                    continue;
                }
                result.push(info);
            }
            if !constructor {
                for interface in info.interfaces.iter().rev() {
                    stack.push((*interface).to_string());
                }
                if !info.super_name.is_empty() {
                    stack.push(info.super_name.to_string());
                }
            }
        }
        if constructor {
            break;
        }
    }
    result
}

fn choose_method(
    program: &Program,
    candidates: Vec<MethodInfo>,
    arg_types: &[JType],
) -> Option<MethodInfo> {
    let arity: Vec<MethodInfo> = candidates
        .iter()
        .filter(|method| method.params.len() == arg_types.len())
        .cloned()
        .collect();
    let pick_most_specific = |pool: Vec<&MethodInfo>, boxing: bool| -> Option<MethodInfo> {
        if pool.is_empty() {
            return None;
        }
        for candidate in &pool {
            let more_specific = pool.iter().all(|other| {
                candidate.descriptor == other.descriptor
                    || candidate
                        .params
                        .iter()
                        .zip(&other.params)
                        .all(|(left, right)| {
                            if boxing {
                                assignable_with_boxing(left, right, program.classes_slice())
                            } else {
                                program.is_assignable(left, right)
                            }
                        })
            });
            if more_specific {
                return Some((*candidate).clone());
            }
        }
        Some((*pool[0]).clone())
    };
    let strict: Vec<&MethodInfo> = arity
        .iter()
        .filter(|method| {
            method
                .params
                .iter()
                .zip(arg_types)
                .all(|(param, arg)| program.is_assignable(arg, param))
        })
        .collect();
    if let Some(selected) = pick_most_specific(strict, false) {
        return Some(selected);
    }
    let loose: Vec<&MethodInfo> = arity
        .iter()
        .filter(|method| {
            method
                .params
                .iter()
                .zip(arg_types)
                .all(|(param, arg)| assignable_with_boxing(arg, param, program.classes_slice()))
        })
        .collect();
    if let Some(selected) = pick_most_specific(loose, true) {
        return Some(selected);
    }
    let mut varargs: Vec<MethodInfo> = candidates
        .into_iter()
        .filter(|method| {
            let Some(JType::Array(element)) = method.params.last() else {
                return false;
            };
            if method.params.len() - 1 > arg_types.len() {
                return false;
            }
            let fixed = method.params.len() - 1;
            method.params[..fixed]
                .iter()
                .zip(&arg_types[..fixed])
                .all(|(param, arg)| assignable_with_boxing(arg, param, program.classes_slice()))
                && arg_types[fixed..]
                    .iter()
                    .all(|arg| varargs_arg_compatible(program, arg, element))
        })
        .collect();
    if !varargs.is_empty() {
        let mut best = varargs.remove(0);
        for candidate in varargs {
            let a_fixed = best.params.len().saturating_sub(1);
            let b_fixed = candidate.params.len().saturating_sub(1);
            let mut more = true;
            let arg_len = arg_types.len();
            for index in 0..arg_len {
                let left = if index < a_fixed {
                    &candidate.params[index]
                } else {
                    match candidate.params.last() {
                        Some(JType::Array(element)) => element.as_ref(),
                        Some(other) => other,
                        None => &JType::Object("java/lang/Object".into()),
                    }
                };
                let right = if index < b_fixed {
                    &best.params[index]
                } else {
                    match best.params.last() {
                        Some(JType::Array(element)) => element.as_ref(),
                        Some(other) => other,
                        None => &JType::Object("java/lang/Object".into()),
                    }
                };
                if !assignable_with_boxing(left, right, program.classes_slice()) {
                    more = false;
                    break;
                }
            }
            if more {
                best = candidate;
            }
        }
        Some(best)
    } else {
        arity.into_iter().next()
    }
}

fn varargs_arg_compatible(program: &Program, arg: &JType, element: &JType) -> bool {
    assignable_with_boxing(arg, element, program.classes_slice())
}

fn external_method_info(
    program: &Program,
    owner: &str,
    name: &str,
    arg_types: &[JType],
    force_static: bool,
) -> Option<MethodInfo> {
    let candidates = method_candidates(program, owner, name);
    let mut info = choose_method(program, candidates, arg_types)?;
    if force_static {
        info.flags |= ACC_STATIC;
    }
    Some(info)
}

fn jdk_constant_field(owner: &str, name: &str) -> Option<(JType, ConstValue)> {
    match (owner, name) {
        ("java/lang/Math", "PI") => Some((
            JType::Double,
            ConstValue::Double(core::f64::consts::PI.to_bits()),
        )),
        ("java/lang/Math", "E") => Some((
            JType::Double,
            ConstValue::Double(core::f64::consts::E.to_bits()),
        )),
        ("java/lang/Integer", "MAX_VALUE") => Some((JType::Int, ConstValue::Integer(i32::MAX))),
        ("java/lang/Integer", "MIN_VALUE") => Some((JType::Int, ConstValue::Integer(i32::MIN))),
        ("java/lang/Integer", "SIZE") => Some((JType::Int, ConstValue::Integer(32))),
        ("java/lang/Integer", "BYTES") => Some((JType::Int, ConstValue::Integer(4))),
        ("java/lang/Long", "MAX_VALUE") => Some((JType::Long, ConstValue::Long(i64::MAX))),
        ("java/lang/Long", "MIN_VALUE") => Some((JType::Long, ConstValue::Long(i64::MIN))),
        ("java/lang/Long", "SIZE") => Some((JType::Int, ConstValue::Integer(64))),
        ("java/lang/Long", "BYTES") => Some((JType::Int, ConstValue::Integer(8))),
        ("java/lang/Short", "MAX_VALUE") => Some((JType::Short, ConstValue::Integer(32767))),
        ("java/lang/Short", "MIN_VALUE") => Some((JType::Short, ConstValue::Integer(-32768))),
        ("java/lang/Short", "SIZE") => Some((JType::Int, ConstValue::Integer(16))),
        ("java/lang/Short", "BYTES") => Some((JType::Int, ConstValue::Integer(2))),
        ("java/lang/Byte", "MAX_VALUE") => Some((JType::Byte, ConstValue::Integer(127))),
        ("java/lang/Byte", "MIN_VALUE") => Some((JType::Byte, ConstValue::Integer(-128))),
        ("java/lang/Byte", "SIZE") => Some((JType::Int, ConstValue::Integer(8))),
        ("java/lang/Byte", "BYTES") => Some((JType::Int, ConstValue::Integer(1))),
        ("java/lang/Character", "MAX_VALUE") => Some((JType::Char, ConstValue::Integer(65535))),
        ("java/lang/Character", "MIN_VALUE") => Some((JType::Char, ConstValue::Integer(0))),
        ("java/lang/Character", "SIZE") => Some((JType::Int, ConstValue::Integer(16))),
        ("java/lang/Character", "BYTES") => Some((JType::Int, ConstValue::Integer(2))),
        ("java/lang/Float", "MAX_VALUE") => {
            Some((JType::Float, ConstValue::Float(f32::MAX.to_bits())))
        }
        ("java/lang/Float", "MIN_VALUE") => {
            Some((JType::Float, ConstValue::Float(f32::from_bits(1).to_bits())))
        }
        ("java/lang/Float", "NaN") => Some((JType::Float, ConstValue::Float(f32::NAN.to_bits()))),
        ("java/lang/Float", "POSITIVE_INFINITY") => {
            Some((JType::Float, ConstValue::Float(f32::INFINITY.to_bits())))
        }
        ("java/lang/Float", "NEGATIVE_INFINITY") => {
            Some((JType::Float, ConstValue::Float(f32::NEG_INFINITY.to_bits())))
        }
        ("java/lang/Double", "MAX_VALUE") => {
            Some((JType::Double, ConstValue::Double(f64::MAX.to_bits())))
        }
        ("java/lang/Double", "MIN_VALUE") => Some((
            JType::Double,
            ConstValue::Double(f64::from_bits(1).to_bits()),
        )),
        ("java/lang/Double", "NaN") => {
            Some((JType::Double, ConstValue::Double(f64::NAN.to_bits())))
        }
        ("java/lang/Double", "POSITIVE_INFINITY") => {
            Some((JType::Double, ConstValue::Double(f64::INFINITY.to_bits())))
        }
        ("java/lang/Double", "NEGATIVE_INFINITY") => Some((
            JType::Double,
            ConstValue::Double(f64::NEG_INFINITY.to_bits()),
        )),
        _ => None,
    }
}

fn field_from_jdk(sig: &'static crate::jdk_table::FieldSig, owner: &str) -> FieldInfo {
    let ty = jtype_from_descriptor(sig.desc);
    let constant = match &sig.constant {
        Some(crate::jdk_table::FieldConstant::Int(value)) => Some(ConstValue::Integer(*value)),
        Some(crate::jdk_table::FieldConstant::Long(value)) => Some(ConstValue::Long(*value)),
        Some(crate::jdk_table::FieldConstant::Float(bits)) => Some(ConstValue::Float(*bits)),
        Some(crate::jdk_table::FieldConstant::Double(bits)) => Some(ConstValue::Double(*bits)),
        Some(crate::jdk_table::FieldConstant::String(value)) => {
            Some(ConstValue::String((*value).to_string()))
        }
        None => None,
    };
    let mut flags = 0u16;
    if sig.is_static {
        flags |= ACC_STATIC;
    }
    if constant.is_some() {
        flags |= 0x0010;
    }
    FieldInfo {
        owner: owner.to_string(),
        name: sig.name.to_string(),
        ty,
        flags,
        constant,
    }
}

fn resolve_field_in_hierarchy(program: &Program, start: &str, name: &str) -> Option<FieldInfo> {
    let mut visited: Vec<String> = Vec::new();
    let mut stack: Vec<String> = alloc::vec![start.to_string()];
    while let Some(current) = stack.pop() {
        if visited.iter().any(|entry| entry == &current) {
            continue;
        }
        visited.push(current.clone());
        if let Some(class) = program.class_by_internal(&current) {
            if let Some(field) = class.fields.iter().find(|field| field.name == name) {
                if current == start || field.flags & ACC_PRIVATE == 0 {
                    return Some(FieldInfo {
                        owner: class.internal_name.clone(),
                        name: field.name.clone(),
                        ty: field.ty.clone(),
                        flags: field.flags,
                        constant: field.constant.clone(),
                    });
                }
                return None;
            }
            for interface in class.interfaces.iter().rev() {
                stack.push(interface.clone());
            }
            if !class.super_name.is_empty() {
                stack.push(class.super_name.clone());
            }
        } else if let Some(info) = crate::jdk_lookup::class_info(&current) {
            if let Some(sig) = crate::jdk_lookup::find_field(&current, name) {
                return Some(field_from_jdk(sig, &current));
            }
            for interface in info.interfaces.iter().rev() {
                stack.push((*interface).to_string());
            }
            if !info.super_name.is_empty() {
                stack.push(info.super_name.to_string());
            }
        }
    }
    None
}

fn external_field_info(
    program: &Program,
    owner: &str,
    name: &str,
    is_static: bool,
) -> Option<FieldInfo> {
    if let Some((ty, constant)) = jdk_constant_field(owner, name) {
        return Some(FieldInfo {
            owner: owner.to_string(),
            name: name.to_string(),
            ty,
            flags: ACC_STATIC | 0x0010,
            constant: Some(constant),
        });
    }
    let mut field = resolve_field_in_hierarchy(program, owner, name)?;
    if is_static {
        field.flags |= ACC_STATIC;
    }
    Some(field)
}

pub(crate) fn collect_constant_refs(program: &Program, class: &ClassDecl) -> Vec<String> {
    use crate::model::{AnnotationDecl, AnnotationValue};
    let _ = (
        core::marker::PhantomData::<AnnotationDecl>,
        core::marker::PhantomData::<AnnotationValue>,
    );
    let dummy = MethodDecl {
        name: String::new(),
        flags: 0,
        return_ty: JType::Void,
        params: Vec::new(),
        body: None,
        line: 0,
        closing_line: 0,
        is_constructor: false,
        synthetic_default: false,
        descriptor: String::new(),
        signature: None,
        throws: Vec::new(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: None,
        accessor: None,
    };
    let mut pool = ConstantPool::new();
    let mut bootstraps = Vec::new();
    let mut scanner = MethodGen {
        program,
        class,
        method: &dummy,
        pool: &mut pool,
        bootstraps: &mut bootstraps,
        code: Vec::new(),
        labels: Vec::new(),
        fixups: Vec::new(),
        switch_fixups: Vec::new(),
        lines: Vec::new(),
        pending_line: None,
        last_line: None,
        suppress_next_line: false,
        locals: Vec::new(),
        scopes: Vec::new(),
        stack: Vec::new(),
        defined: Vec::new(),
        stack_height: 0,
        max_stack: 0,
        max_locals: 0,
        reachable: true,
        loops: Vec::new(),
        local_visibility_floor: 0,
        pending_handlers: Vec::new(),
        finalizers: Vec::new(),
        this_initialized: true,
        this_init_pc: None,
        type_bounds: BTreeMap::new(),
        expected_gtype: None,
        raw_field_access: false,
        in_instance_init: false,
        call_generic_cache: RefCell::new(BTreeMap::new()),
    };
    let mut out = Vec::new();
    let mut tasks: Vec<(u32, usize, usize)> = Vec::new();
    for (index, method) in class.methods.iter().enumerate() {
        if method.body.is_some() {
            tasks.push((method.line, 0, index));
        }
    }
    for (index, item) in class.instance_init.iter().enumerate() {
        tasks.push((init_item_line(item), 1, index));
    }
    for (index, item) in class.static_init.iter().enumerate() {
        tasks.push((init_item_line(item), 2, index));
    }
    for (index, constant) in class.enum_constants.iter().enumerate() {
        tasks.push((constant.line, 3, index));
    }
    tasks.sort_by_key(|(line, order, index)| (*line, *order, *index));
    for (_, order, index) in tasks {
        match order {
            0 => {
                let method = &class.methods[index];
                if let Some(body) = &method.body {
                    scanner.push_scope();
                    for param in &method.params {
                        scanner.declare_local(&param.name, param.ty.clone(), 0, 0);
                    }
                    scanner.scan_block_refs(body, &mut out);
                    scanner.pop_scope();
                }
            }
            1 => {
                if let crate::model::InitItem::Field { expr, .. } = &class.instance_init[index] {
                    scanner.scan_expr_refs(expr, &mut out);
                } else if let crate::model::InitItem::Block(block) = &class.instance_init[index] {
                    scanner.scan_block_refs(block, &mut out);
                }
            }
            2 => {
                if let crate::model::InitItem::Field { expr, .. } = &class.static_init[index] {
                    scanner.scan_expr_refs(expr, &mut out);
                } else if let crate::model::InitItem::Block(block) = &class.static_init[index] {
                    scanner.scan_block_refs(block, &mut out);
                }
            }
            3 => {
                for arg in &class.enum_constants[index].args {
                    scanner.scan_expr_refs(arg, &mut out);
                }
            }
            _ => {}
        }
    }
    let mut constant_field_refs = Vec::new();
    for field in &class.fields {
        if field.flags & ACC_STATIC != 0
            && field.constant.is_some()
            && let Some(init) = &field.constant_init
        {
            scanner.scan_const_field_refs(init, &mut constant_field_refs);
        }
    }
    out.extend(constant_field_refs.into_iter().rev());
    out
}

fn init_item_line(item: &crate::model::InitItem) -> u32 {
    match item {
        crate::model::InitItem::Field { line, .. } => *line,
        crate::model::InitItem::Block(block) => block_first_line(block),
    }
}

pub(crate) struct MethodGen<'a> {
    program: &'a Program,
    class: &'a ClassDecl,
    method: &'a MethodDecl,
    pool: &'a mut ConstantPool,
    bootstraps: &'a mut Vec<BootstrapMethod>,
    code: Vec<u8>,
    labels: Vec<LabelInfo>,
    fixups: Vec<Fixup>,
    switch_fixups: Vec<SwitchFixup>,
    lines: Vec<(u32, u32)>,
    pending_line: Option<u32>,
    last_line: Option<u32>,
    suppress_next_line: bool,
    locals: Vec<LocalVarInfo>,
    scopes: Vec<Vec<usize>>,
    stack: Vec<VType>,
    defined: Vec<bool>,
    stack_height: u16,
    max_stack: u16,
    max_locals: u16,
    reachable: bool,
    loops: Vec<LoopContext>,
    local_visibility_floor: usize,
    pending_handlers: Vec<PendingHandler>,
    finalizers: Vec<FinalizerFrame>,
    this_initialized: bool,
    this_init_pc: Option<u32>,
    type_bounds: BTreeMap<String, GType>,
    expected_gtype: Option<GType>,
    raw_field_access: bool,
    in_instance_init: bool,
    call_generic_cache: RefCell<BTreeMap<(usize, usize, usize), CallGenericInfo>>,
}

impl<'a> MethodGen<'a> {
    pub(crate) fn compile(
        program: &'a Program,
        class: &'a ClassDecl,
        method: &'a MethodDecl,
        pool: &'a mut ConstantPool,
        bootstraps: &'a mut Vec<BootstrapMethod>,
    ) -> CompiledMethod {
        let mut generator = Self {
            program,
            class,
            method,
            pool,
            bootstraps,
            code: Vec::new(),
            labels: Vec::new(),
            fixups: Vec::new(),
            switch_fixups: Vec::new(),
            lines: Vec::new(),
            pending_line: None,
            last_line: None,
            suppress_next_line: false,
            locals: Vec::new(),
            scopes: Vec::new(),
            stack: Vec::new(),
            defined: Vec::new(),
            stack_height: 0,
            max_stack: 0,
            max_locals: 0,
            reachable: true,
            loops: Vec::new(),
            local_visibility_floor: 0,
            pending_handlers: Vec::new(),
            finalizers: Vec::new(),
            this_initialized: !method.is_constructor,
            this_init_pc: None,
            type_bounds: BTreeMap::new(),
            expected_gtype: None,
            raw_field_access: false,
            in_instance_init: false,
            call_generic_cache: RefCell::new(BTreeMap::new()),
        };
        generator.emit_method();
        generator.finish()
    }

    // ------------------------------------------------------------------
    // Low-level emission
    // ------------------------------------------------------------------

    fn set_line(&mut self, line: u32) {
        self.pending_line = Some(line);
    }

    fn flush_line(&mut self) {
        if let Some(line) = self.pending_line.take() {
            let pc = self.code.len() as u32;
            if self
                .lines
                .last()
                .is_some_and(|(entry_pc, _)| *entry_pc == pc)
            {
                self.lines.pop();
                self.last_line = self.lines.last().map(|(_, entry_line)| *entry_line);
            }
            if self.last_line != Some(line) {
                self.lines.push((pc, line));
                self.last_line = Some(line);
            }
        }
    }

    fn emit_op(&mut self, opcode: u8) {
        self.flush_line();
        self.code.push(opcode);
    }

    fn emit_u1(&mut self, opcode: u8, arg: u8) {
        self.flush_line();
        self.code.push(opcode);
        self.code.push(arg);
    }

    fn emit_u2(&mut self, opcode: u8, arg: u16) {
        self.flush_line();
        self.code.push(opcode);
        self.code.extend_from_slice(&arg.to_be_bytes());
    }

    fn emit_ldc(&mut self, index: u16) {
        if index <= u8::MAX as u16 {
            self.emit_u1(0x12, index as u8);
        } else {
            self.emit_u2(0x13, index);
        }
    }

    fn push_stack(&mut self, ty: VType) {
        self.stack_height += ty.slots();
        if self.stack_height > self.max_stack {
            self.max_stack = self.stack_height;
        }
        self.stack.push(ty);
    }

    fn pop_stack(&mut self) -> VType {
        let ty = self.stack.pop().unwrap_or(VType::Top);
        self.stack_height = self.stack_height.saturating_sub(ty.slots());
        ty
    }

    fn sync_stack_height(&mut self) {
        self.stack_height = self.stack.iter().map(VType::slots).sum();
        if self.stack_height > self.max_stack {
            self.max_stack = self.stack_height;
        }
    }

    fn new_label(&mut self) -> usize {
        let id = self.labels.len();
        self.labels.push(LabelInfo {
            offset: None,
            frame_stack: None,
            expected_stack: None,
            frame_defined: None,
            expected_defined: None,
            referenced: false,
            frame_needed: false,
        });
        id
    }

    fn mark_frame_needed(&mut self, label: usize) {
        self.labels[label].frame_needed = true;
    }

    fn mark_defined_range(&mut self, slot: u16, size: u16) {
        let end = slot as usize + size as usize;
        if self.defined.len() < end {
            self.defined.resize(end, false);
        }
        for defined in self.defined.iter_mut().take(end).skip(slot as usize) {
            *defined = true;
        }
    }

    fn clear_defined_range(&mut self, slot: u16, size: u16) {
        let end = slot as usize + size as usize;
        for index in slot as usize..end.min(self.defined.len()) {
            self.defined[index] = false;
        }
    }

    fn merge_defined(left: &[bool], right: &[bool]) -> Vec<bool> {
        let len = left.len().max(right.len());
        (0..len)
            .map(|index| {
                left.get(index).copied().unwrap_or(false)
                    && right.get(index).copied().unwrap_or(false)
            })
            .collect()
    }

    fn reference_label(&mut self, label: usize, stack: Vec<VType>) {
        let merge = self
            .labels
            .get(label)
            .and_then(|info| info.expected_stack.clone())
            .map(|existing| self.merge_vtype_stacks(&existing, &stack))
            .unwrap_or(stack);
        let current_defined = self.defined.clone();
        let info = &mut self.labels[label];
        info.referenced = true;
        if info.offset.is_some() {
            if info.frame_stack.is_none() {
                info.frame_stack = Some(merge);
            }
        } else {
            if info.expected_stack.is_none() || info.expected_stack.as_ref() != Some(&merge) {
                info.expected_stack = Some(merge);
            }
            let merged_defined = match info.expected_defined.clone() {
                Some(existing) => Self::merge_defined(&existing, &current_defined),
                None => current_defined,
            };
            info.expected_defined = Some(merged_defined);
        }
    }

    fn merge_vtype_stacks(&self, left: &[VType], right: &[VType]) -> Vec<VType> {
        if left.len() != right.len() {
            return right.to_vec();
        }
        left.iter()
            .zip(right.iter())
            .map(|(a, b)| self.merge_vtype(a, b))
            .collect()
    }

    fn merge_vtype(&self, left: &VType, right: &VType) -> VType {
        if left == right {
            return left.clone();
        }
        match (left, right) {
            (VType::Null, other) => other.clone(),
            (other, VType::Null) => other.clone(),
            (VType::Object(_), VType::Object(_)) => {
                let left_ty = vtype_to_jtype(left);
                let right_ty = vtype_to_jtype(right);
                if self.program.is_assignable(&left_ty, &right_ty) {
                    return right.clone();
                }
                if self.program.is_assignable(&right_ty, &left_ty) {
                    return left.clone();
                }
                let lub = self.common_supertype_of(&[left_ty, right_ty]);
                VType::from_jtype(&lub)
            }
            (VType::UninitializedThis, VType::Object(name))
                if name == &self.class.internal_name =>
            {
                VType::Object(name.clone())
            }
            (VType::Object(name), VType::UninitializedThis)
                if name == &self.class.internal_name =>
            {
                VType::Object(name.clone())
            }
            _ => left.clone(),
        }
    }

    fn place_label(&mut self, label: usize) {
        let pc = self.code.len() as u32;
        let expected = self.labels[label].expected_stack.clone();
        let expected_defined = self.labels[label].expected_defined.clone();
        let referenced = self.labels[label].referenced;
        let fallthrough_reachable = self.reachable;
        let fallthrough_stack = self.stack.clone();
        let fallthrough_defined = self.defined.clone();
        let stack = match expected {
            Some(expected) if fallthrough_reachable => {
                self.merge_vtype_stacks(&expected, &fallthrough_stack)
            }
            Some(expected) => expected,
            None => fallthrough_stack,
        };
        let defined = match expected_defined {
            Some(expected) if fallthrough_reachable => {
                Self::merge_defined(&expected, &fallthrough_defined)
            }
            Some(expected) => expected,
            None => fallthrough_defined,
        };
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.frame_stack = Some(stack.clone());
        info.frame_defined = Some(defined.clone());
        self.stack = stack;
        self.defined = defined;
        self.reachable = fallthrough_reachable || referenced;
        self.sync_stack_height();
    }

    #[allow(dead_code)]
    fn place_handler_label(&mut self, label: usize, stack: Vec<VType>) {
        let defined = self.defined.clone();
        self.place_handler_label_defined(label, stack, defined);
    }

    fn place_handler_label_defined(&mut self, label: usize, stack: Vec<VType>, defined: Vec<bool>) {
        let pc = self.code.len() as u32;
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.referenced = true;
        info.frame_needed = true;
        info.frame_stack = Some(stack.clone());
        info.expected_stack = Some(stack.clone());
        info.frame_defined = Some(defined.clone());
        info.expected_defined = Some(defined.clone());
        self.stack = stack;
        self.defined = defined;
        self.reachable = true;
        self.sync_stack_height();
    }

    fn emit_branch(&mut self, opcode: u8, label: usize) {
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(opcode);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: false,
            switch_break: false,
            chain_follow: false,
            no_chain: false,
        });
    }

    fn emit_goto(&mut self, label: usize) {
        self.emit_branch(0xa7, label);
        self.reachable = false;
    }

    fn emit_goto_chain_follow(&mut self, label: usize) {
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(0xa7);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: false,
            switch_break: false,
            chain_follow: true,
            no_chain: false,
        });
        self.reachable = false;
    }

    fn emit_goto_no_chain(&mut self, label: usize) {
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(0xa7);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: false,
            switch_break: false,
            chain_follow: false,
            no_chain: true,
        });
        self.reachable = false;
    }

    fn emit_break_goto(&mut self, label: usize) {
        self.emit_break_goto_with_switch(label, false);
    }

    fn emit_switch_break_goto(&mut self, label: usize) {
        self.emit_break_goto_with_switch(label, true);
    }

    fn emit_break_goto_with_switch(&mut self, label: usize, switch_break: bool) {
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(0xa7);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: true,
            switch_break,
            chain_follow: false,
            no_chain: false,
        });
        self.reachable = false;
    }

    // ------------------------------------------------------------------
    // Line number and local variable helpers
    // ------------------------------------------------------------------

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn clear_locals_below_scope(&mut self, scope_depth: usize) {
        if self.scopes.len() <= scope_depth {
            return;
        }
        let mut ranges: Vec<(u16, u16)> = Vec::new();
        for scope in self.scopes.iter().skip(scope_depth) {
            for &index in scope {
                if let Some(local) = self.locals.get(index)
                    && !local.is_constant
                {
                    ranges.push((local.slot, local.ty.slots()));
                }
            }
        }
        for (slot, size) in ranges {
            self.clear_defined_range(slot, size);
        }
    }

    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            let pc = self.code.len() as u32;
            let mut to_clear: Vec<(u16, u16)> = Vec::new();
            for index in scope {
                if let Some(local) = self.locals.get_mut(index) {
                    local.end = Some(pc);
                    if !local.is_constant {
                        to_clear.push((local.slot, local.ty.slots()));
                    }
                }
            }
            for (slot, size) in to_clear {
                self.clear_defined_range(slot, size);
            }
        }
    }

    fn allocate_slot(&mut self, size: u16) -> u16 {
        let mut slot = 0u16;
        loop {
            let mut conflict = false;
            for local in &self.locals {
                if local.end.is_some() || local.is_constant {
                    continue;
                }
                let local_size = local.ty.slots();
                let local_end = local.slot + local_size;
                let candidate_end = slot + size;
                if slot < local_end && local.slot < candidate_end {
                    conflict = true;
                    slot = local_end;
                    break;
                }
            }
            if !conflict {
                if slot + size > self.max_locals {
                    self.max_locals = slot + size;
                }
                return slot;
            }
        }
    }

    fn allocate_fresh_slot(&mut self, size: u16) -> u16 {
        let slot = self.max_locals;
        if slot + size > self.max_locals {
            self.max_locals = slot + size;
        }
        slot
    }

    fn declare_local(&mut self, name: &str, ty: JType, slot: u16, start: u32) {
        let index = self.locals.len();
        let gty = GType::from_jtype(&ty);
        self.locals.push(LocalVarInfo {
            name: name.to_string(),
            ty,
            gty,
            slot,
            start,
            end: None,
            const_value: None,
            is_constant: false,
        });
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(index);
        }
        if slot + self.locals[index].ty.slots() > self.max_locals {
            self.max_locals = slot + self.locals[index].ty.slots();
        }
    }

    fn active_local(&self, name: &str) -> Option<(u16, JType)> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .map(|(_, local)| (local.slot, local.ty.clone()))
    }

    fn active_local_gtype(&self, name: &str) -> Option<GType> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .map(|(_, local)| local.gty.clone())
    }

    fn end_all_locals(&mut self) {
        let pc = self.code.len() as u32;
        for local in &mut self.locals {
            if local.end.is_none() {
                local.end = Some(pc);
            }
        }
        self.scopes.clear();
    }

    // ------------------------------------------------------------------
    // Method setup and finish
    // ------------------------------------------------------------------

    fn emit_method(&mut self) {
        self.type_bounds.clear();
        if let Some(class_generic) = self.class_generic_info(&self.class.internal_name) {
            for (name, bound) in class_generic.bounds {
                self.type_bounds.insert(name, bound);
            }
        }
        let method_generic = self.method.signature.as_deref().map(parse_method_signature);
        if let Some(method_generic) = &method_generic {
            for (name, bound) in &method_generic.bounds {
                self.type_bounds.insert(name.clone(), bound.clone());
            }
        }
        self.push_scope();
        let is_static = self.method.flags & ACC_STATIC != 0;
        let mut next_slot = 0u16;
        if !is_static {
            let this_ty = JType::Object(self.class.internal_name.clone());
            self.declare_local("this", this_ty, next_slot, 0);
            let this_gtype = self.self_gtype();
            if let Some(local) = self.locals.last_mut() {
                local.gty = this_gtype;
            }
            next_slot += 1;
        }
        for (index, param) in self.method.params.iter().enumerate() {
            let size = param.ty.slots();
            self.declare_local(&param.name, param.ty.clone(), next_slot, 0);
            let param_gtype = method_generic
                .as_ref()
                .and_then(|generic| generic.params.get(index))
                .cloned()
                .unwrap_or_else(|| GType::from_jtype(&param.ty));
            if let Some(local) = self.locals.last_mut() {
                local.gty = param_gtype;
            }
            next_slot += size;
        }
        self.max_locals = next_slot;
        if next_slot > 0 {
            self.mark_defined_range(0, next_slot);
        }
        if let Some(accessor) = self.method.accessor.clone() {
            self.emit_accessor(&accessor);
        } else if let Some(bridge) = self.method.bridge.clone() {
            self.emit_bridge(&bridge);
        } else if self.method.enum_synthetic != 0 {
            self.emit_enum_synthetic(self.method.enum_synthetic);
        } else if self.method.is_constructor {
            self.emit_constructor();
        } else if self.method.name == "<clinit>" {
            self.emit_clinit();
        } else if let Some(body) = &self.method.body {
            self.emit_block_contents(body);
            if self.reachable && self.method.return_ty == JType::Void {
                self.set_line(self.method.closing_line);
                self.emit_op(0xb1);
                self.reachable = false;
            }
        } else if self.method.return_ty == JType::Void {
            // Abstract/no-body methods should not be compiled.
        }
        self.end_all_locals();
    }

    fn enum_values_field_name(&self) -> String {
        self.class
            .fields
            .iter()
            .find(|field| {
                field.flags & crate::model::ACC_SYNTHETIC != 0 && field.name.starts_with("$VALUES")
            })
            .map_or_else(|| "$VALUES".into(), |field| field.name.clone())
    }

    fn emit_enum_synthetic(&mut self, kind: u8) {
        let class_name = self.class.internal_name.clone();
        let array_descriptor = format!("[L{class_name};");
        let values_field = self.enum_values_field_name();
        self.set_line(self.class.start_line);
        match kind {
            1 => {
                let field = self
                    .pool
                    .fieldref(&class_name, &values_field, &array_descriptor);
                self.emit_u2(0xb2, field);
                self.push_stack(VType::Object(array_descriptor.clone()));
                let clone = self
                    .pool
                    .methodref(&array_descriptor, "clone", "()Ljava/lang/Object;");
                self.pop_stack();
                self.emit_u2(0xb6, clone);
                self.push_stack(VType::Object("java/lang/Object".into()));
                let class_index = self.pool.class(&array_descriptor);
                self.pop_stack();
                self.emit_u2(0xc0, class_index);
                self.push_stack(VType::Object(array_descriptor.clone()));
                self.emit_op(0xb0);
                self.reachable = false;
            }
            2 => {
                let class_index = self.pool.class(&class_name);
                self.emit_ldc(class_index);
                self.push_stack(VType::Object("java/lang/Class".into()));
                let string_ty = JType::Object("java/lang/String".into());
                self.emit_load(&string_ty, 0);
                let method = self.pool.methodref(
                    "java/lang/Enum",
                    "valueOf",
                    "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
                );
                self.pop_stack();
                self.pop_stack();
                self.emit_u2(0xb8, method);
                self.push_stack(VType::Object("java/lang/Enum".into()));
                self.pop_stack();
                let class_index = self.pool.class(&class_name);
                self.emit_u2(0xc0, class_index);
                self.push_stack(VType::Object(class_name.clone()));
                self.emit_op(0xb0);
                self.reachable = false;
            }
            _ => {
                let count = self.class.enum_constants.len();
                self.emit_int(count as i32);
                self.pop_stack();
                let class_index = self.pool.class(&class_name);
                self.emit_u2(0xbd, class_index);
                self.push_stack(VType::Object(array_descriptor.clone()));
                for (ordinal, constant) in self.class.enum_constants.iter().enumerate() {
                    self.emit_op(0x59);
                    self.push_stack(VType::Object(array_descriptor.clone()));
                    self.emit_int(ordinal as i32);
                    let descriptor = format!("L{class_name};");
                    let field = self.pool.fieldref(&class_name, &constant.name, &descriptor);
                    self.emit_u2(0xb2, field);
                    self.push_stack(VType::Object(class_name.clone()));
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(0x53);
                }
                self.emit_op(0xb0);
                self.reachable = false;
            }
        }
    }

    fn emit_accessor(&mut self, accessor: &AccessorInfo) {
        self.set_line(self.class.line);
        let receiver_ty = JType::Object(accessor.acc_owner.clone());
        let receiver_vtype = VType::from_jtype(&receiver_ty);
        let field_vtype = VType::from_jtype(&accessor.member_ty);
        match &accessor.kind {
            AccessorKind::FieldGet => {
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_u2(0xb2, field);
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype);
                    self.pop_stack();
                    self.emit_u2(0xb4, field);
                }
                self.push_stack(field_vtype);
                self.pop_stack();
                self.emit_op(return_opcode(&accessor.member_ty));
            }
            AccessorKind::FieldAssign => {
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_load(&accessor.member_ty, 0);
                    let value = self.pop_stack();
                    self.push_stack(value.clone());
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5c
                    } else {
                        0x59
                    });
                    self.emit_u2(0xb3, field);
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype);
                    self.emit_load(&accessor.member_ty, 1);
                    let value = self.pop_stack();
                    let receiver = self.pop_stack();
                    self.push_stack(value.clone());
                    self.push_stack(receiver);
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5d
                    } else {
                        0x5a
                    });
                    self.emit_u2(0xb5, field);
                    self.pop_stack();
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                }
                self.emit_op(return_opcode(&accessor.member_ty));
            }
            AccessorKind::FieldBinary(op) => {
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_u2(0xb2, field);
                    self.push_stack(field_vtype.clone());
                    self.pop_stack();
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype.clone());
                    self.emit_op(0x59);
                    self.push_stack(receiver_vtype);
                    self.pop_stack();
                    self.emit_u2(0xb4, field);
                    self.push_stack(field_vtype.clone());
                }
                let rhs_ty = if accessor.member_static {
                    self.method
                        .params
                        .first()
                        .map(|param| param.ty.clone())
                        .unwrap_or_else(|| accessor.member_ty.clone())
                } else {
                    self.method
                        .params
                        .get(1)
                        .map(|param| param.ty.clone())
                        .unwrap_or_else(|| accessor.member_ty.clone())
                };
                self.emit_load(&rhs_ty, usize::from(!accessor.member_static) as u16);
                let bin = assign_to_binop(*op);
                let promoted = if accessor.member_ty.is_int_like() {
                    JType::Int
                } else {
                    accessor.member_ty.clone()
                };
                self.emit_binary_opcode_for_type(bin, &promoted);
                self.convert_stack(&promoted, &accessor.member_ty);
                let value = self.pop_stack();
                if accessor.member_static {
                    self.push_stack(value.clone());
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5c
                    } else {
                        0x59
                    });
                    self.emit_u2(0xb3, field);
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                } else {
                    let receiver = self.pop_stack();
                    self.push_stack(value.clone());
                    self.push_stack(receiver);
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5d
                    } else {
                        0x5a
                    });
                    self.emit_u2(0xb5, field);
                    self.pop_stack();
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                }
                self.emit_op(return_opcode(&accessor.member_ty));
            }
            AccessorKind::FieldIncDec(op) => {
                let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
                let delta = if matches!(op, UnaryOp::PreDec | UnaryOp::PostDec) {
                    -1
                } else {
                    1
                };
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_u2(0xb2, field);
                    self.push_stack(field_vtype.clone());
                    if is_post {
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5a
                        } else {
                            0x59
                        });
                        self.push_stack(field_vtype.clone());
                    }
                    self.emit_inc_dec_value(&accessor.member_ty, delta);
                    if !is_post {
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5a
                        } else {
                            0x59
                        });
                        self.push_stack(field_vtype.clone());
                    }
                    self.emit_u2(0xb3, field);
                    self.pop_stack();
                    self.push_stack(field_vtype);
                    self.pop_stack();
                    self.emit_op(return_opcode(&accessor.member_ty));
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype.clone());
                    self.emit_op(0x59);
                    self.push_stack(receiver_vtype.clone());
                    if is_post {
                        self.emit_u2(0xb4, field);
                        self.pop_stack();
                        self.push_stack(field_vtype.clone());
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5b
                        } else {
                            0x5a
                        });
                        // stack: [old, recv, old]
                        let old = self.pop_stack();
                        let recv = self.pop_stack();
                        let _first = self.pop_stack();
                        self.push_stack(old.clone());
                        self.push_stack(recv);
                        self.push_stack(old);
                        self.emit_inc_dec_value(&accessor.member_ty, delta);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, field);
                        self.push_stack(field_vtype);
                        self.pop_stack();
                        self.emit_op(return_opcode(&accessor.member_ty));
                    } else {
                        self.emit_u2(0xb4, field);
                        self.pop_stack();
                        self.push_stack(field_vtype.clone());
                        self.emit_inc_dec_value(&accessor.member_ty, delta);
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5b
                        } else {
                            0x5a
                        });
                        let new = self.pop_stack();
                        let recv = self.pop_stack();
                        self.push_stack(new.clone());
                        self.push_stack(recv);
                        self.push_stack(new);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, field);
                        self.emit_op(return_opcode(&accessor.member_ty));
                    }
                }
            }
            AccessorKind::MethodCall => {
                let param_types: Vec<JType> = self
                    .method
                    .params
                    .iter()
                    .map(|param| param.ty.clone())
                    .collect();
                let mut slot = 0u16;
                for ty in &param_types {
                    self.emit_load(ty, slot);
                    slot += ty.slots();
                }
                for _ in 0..param_types.len() {
                    self.pop_stack();
                }
                let method = self.pool.methodref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                self.emit_u2(if accessor.member_static { 0xb8 } else { 0xb7 }, method);
                if accessor.member_ty != JType::Void {
                    self.push_stack(VType::from_jtype(&accessor.member_ty));
                    self.pop_stack();
                    self.emit_op(return_opcode(&accessor.member_ty));
                } else {
                    self.emit_op(0xb1);
                }
            }
        }
        self.reachable = false;
    }

    fn emit_bridge(&mut self, bridge: &crate::model::BridgeInfo) {
        self.set_line(self.class.line);
        self.emit_op(0x2a);
        self.push_stack(self.current_this_vtype());
        let mut slot = 1u16;
        for (index, param) in self.method.params.iter().enumerate() {
            self.emit_load(&param.ty, slot);
            slot += param.ty.slots();
            if let Some(target_ty) = bridge.target_params.get(index) {
                if target_ty != &param.ty
                    && target_ty.is_reference()
                    && param.ty.is_reference()
                    && !is_subtype(&param.ty, target_ty, &self.program.classes)
                {
                    let target = match target_ty {
                        JType::Object(name) => name.clone(),
                        other => other.descriptor(),
                    };
                    let class_index = self.pool.class(&target);
                    self.pop_stack();
                    self.emit_u2(0xc0, class_index);
                    self.push_stack(VType::from_jtype(target_ty));
                }
            }
        }
        let is_interface = self.class.flags & crate::model::ACC_INTERFACE != 0;
        let methodref = if is_interface {
            self.pool.interface_methodref(
                &bridge.target_owner,
                &bridge.target_name,
                &bridge.target_desc,
            )
        } else {
            self.pool.methodref(
                &bridge.target_owner,
                &bridge.target_name,
                &bridge.target_desc,
            )
        };
        for _ in 0..=self.method.params.len() {
            self.pop_stack();
        }
        if is_interface {
            self.emit_u2(0xb9, methodref);
            let count = 1u16
                + self
                    .method
                    .params
                    .iter()
                    .map(|param| param.ty.slots())
                    .sum::<u16>();
            self.code.push(count as u8);
            self.code.push(0);
        } else {
            let opcode = if bridge.is_special { 0xb7 } else { 0xb6 };
            self.emit_u2(opcode, methodref);
        }
        if self.method.return_ty != JType::Void {
            self.push_stack(VType::from_jtype(&bridge.target_return_ty));
            if let Some(cast_ty) = &bridge.return_cast {
                let target = match cast_ty {
                    JType::Object(name) => name.clone(),
                    other => other.descriptor(),
                };
                let class_index = self.pool.class(&target);
                self.pop_stack();
                self.emit_u2(0xc0, class_index);
                self.push_stack(VType::from_jtype(cast_ty));
            }
        }
        let return_opcode = return_opcode(&self.method.return_ty);
        self.emit_op(return_opcode);
        self.reachable = false;
    }

    fn emit_resource_close(&mut self, ty: &JType, slot: u16) {
        let mut owner = match ty {
            JType::Object(name) => name.clone(),
            other => other.descriptor(),
        };
        let mut close_info = external_method_info(self.program, &owner, "close", &[], false);
        if close_info.is_none() && owner != "java/lang/AutoCloseable" {
            owner = "java/lang/AutoCloseable".into();
            close_info = external_method_info(self.program, &owner, "close", &[], false);
        }
        let interface_owner = self
            .program
            .class_by_internal(&owner)
            .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
            || close_info
                .as_ref()
                .is_some_and(|info| info.flags & crate::model::ACC_INTERFACE != 0);
        self.emit_load(ty, slot);
        self.pop_stack();
        if matches!(ty, JType::Object(_))
            && !self
                .program
                .is_assignable(ty, &JType::Object(owner.clone()))
        {
            let class_index = self.pool.class(&owner);
            self.emit_u2(0xc0, class_index);
            self.push_stack(VType::Object(owner.clone()));
            self.pop_stack();
        }
        if interface_owner {
            let methodref = self.pool.interface_methodref(&owner, "close", "()V");
            self.emit_u2(0xb9, methodref);
            self.code.push(1);
            self.code.push(0);
        } else {
            let methodref = self.pool.methodref(&owner, "close", "()V");
            self.emit_u2(0xb6, methodref);
        }
    }

    fn emit_twr(
        &mut self,
        resources: &[crate::model::ResourceDecl],
        body: &Block,
        try_line: u32,
        root_multiple: bool,
    ) {
        let Some(resource) = resources.first() else {
            self.emit_block(body);
            return;
        };
        self.push_scope();
        let ty = resource
            .ty
            .clone()
            .or_else(|| resource.init.as_ref().map(|expr| self.expr_type(expr)))
            .unwrap_or(JType::Object("java/lang/Object".into()));
        let Some(init) = &resource.init else {
            self.emit_block(body);
            self.pop_scope();
            return;
        };
        self.set_line(resource.line);
        self.emit_expr_as(init, &ty);
        let resource_slot = self.allocate_slot(ty.slots());
        self.emit_store(&ty, resource_slot);
        let start = self.code.len() as u32;
        self.declare_local(
            resource.name.as_deref().unwrap_or(""),
            ty.clone(),
            resource_slot,
            start,
        );
        let needs_null_check = !matches!(init, Expr::New { .. });
        let close_line = if root_multiple && body.statements.is_empty() {
            try_line
        } else {
            body.closing_line
        };
        let end_label = self.new_label();
        let start_pc = self.code.len() as u32;
        let body_entry_defined = self.defined.clone();
        self.finalizers.push(FinalizerFrame {
            gaps: Vec::new(),
            kind: FinalizerKind::TwrClose {
                ty: ty.clone(),
                slot: resource_slot,
                needs_null_check,
                line: close_line,
            },
        });
        if resources.len() > 1 {
            self.emit_twr(&resources[1..], body, try_line, root_multiple);
        } else {
            self.emit_block(body);
        }
        let end_pc = self.code.len() as u32;
        let empty_try_body = start_pc == end_pc;
        let frame_index = self.finalizers.len() - 1;
        let body_gaps = self.finalizers[frame_index].gaps.clone();
        if self.reachable {
            self.emit_finalizer_body_skip(frame_index, Some(end_label));
            if !empty_try_body && self.reachable {
                self.emit_goto_no_chain(end_label);
            }
            self.finish_finalizer_gap(frame_index);
        }
        // Current resource's own handler is outside its try body; remove frame now.
        self.finalizers.pop();
        if empty_try_body {
            self.place_label(end_label);
            self.pop_scope();
            return;
        }
        let throwable_ty = JType::Object("java/lang/Throwable".into());
        let primary_handler = self.new_label();
        let throwable_class = self.pool.class("java/lang/Throwable");
        self.place_handler_label_defined(
            primary_handler,
            alloc::vec![VType::Object("java/lang/Throwable".into())],
            body_entry_defined,
        );
        let mut startseg = start_pc;
        let mut index = 0usize;
        while index + 1 < body_gaps.len() {
            let gap_start = body_gaps[index];
            let gap_end = body_gaps[index + 1];
            if gap_start > startseg && gap_start <= end_pc {
                self.pending_handlers.push(PendingHandler {
                    start: startseg,
                    end: gap_start.min(end_pc),
                    handler: primary_handler,
                    catch_index: throwable_class,
                });
            }
            startseg = gap_end;
            index += 2;
        }
        if startseg < end_pc {
            self.pending_handlers.push(PendingHandler {
                start: startseg,
                end: end_pc,
                handler: primary_handler,
                catch_index: throwable_class,
            });
        }
        if start_pc == end_pc {
            // Keep label placed below; still generate handler body matching javac.
        }
        self.set_line(try_line);
        self.push_scope();
        let primary_slot = self.allocate_slot(1);
        self.emit_store(&throwable_ty, primary_slot);
        let start_local = self.code.len() as u32;
        self.declare_local("", throwable_ty.clone(), primary_slot, start_local);
        let rethrow_label = self.new_label();
        if needs_null_check {
            self.emit_load(&ty, resource_slot);
            self.pop_stack();
            self.emit_branch(0xc6, rethrow_label);
        }
        let close_start = self.code.len() as u32;
        let close_entry_defined = self.defined.clone();
        self.emit_resource_close(&ty, resource_slot);
        let close_end = self.code.len() as u32;
        self.emit_goto(rethrow_label);
        let suppressed_handler = self.new_label();
        self.place_handler_label_defined(
            suppressed_handler,
            alloc::vec![VType::Object("java/lang/Throwable".into())],
            close_entry_defined,
        );
        self.push_scope();
        let suppressed_slot = self.allocate_slot(1);
        self.emit_store(&throwable_ty, suppressed_slot);
        let suppressed_start = self.code.len() as u32;
        self.declare_local("", throwable_ty.clone(), suppressed_slot, suppressed_start);
        self.emit_load(&throwable_ty, primary_slot);
        self.emit_load(&throwable_ty, suppressed_slot);
        self.pop_stack();
        self.pop_stack();
        let add_suppressed = self.pool.methodref(
            "java/lang/Throwable",
            "addSuppressed",
            "(Ljava/lang/Throwable;)V",
        );
        self.emit_u2(0xb6, add_suppressed);
        self.pop_scope();
        self.place_label(rethrow_label);
        self.emit_load(&throwable_ty, primary_slot);
        self.pop_stack();
        self.emit_op(0xbf);
        self.reachable = false;
        self.pop_scope();
        self.pop_scope();
        self.pending_handlers.push(PendingHandler {
            start: close_start,
            end: close_end,
            handler: suppressed_handler,
            catch_index: throwable_class,
        });
        self.place_label(end_label);
    }

    fn emit_finalizer_body(&mut self, index: usize) {
        self.emit_finalizer_body_skip(index, None);
    }

    fn emit_finalizer_body_skip(&mut self, index: usize, skip_target: Option<usize>) {
        let start_pc = self.code.len() as u32;
        self.finalizers[index].gaps.push(start_pc);
        let kind = self.finalizers[index].kind.clone();
        let removed = self.finalizers.split_off(index);
        match &kind {
            FinalizerKind::Empty => {}
            FinalizerKind::Block(block) => {
                self.emit_block(block);
            }
            FinalizerKind::TwrClose {
                ty,
                slot,
                needs_null_check,
                line,
            } => {
                self.set_line(*line);
                if *needs_null_check {
                    let skip = skip_target.unwrap_or_else(|| self.new_label());
                    self.emit_load(ty, *slot);
                    self.pop_stack();
                    self.emit_branch(0xc6, skip);
                    self.emit_resource_close(ty, *slot);
                    if skip_target.is_none() {
                        self.place_label(skip);
                    }
                } else {
                    self.emit_resource_close(ty, *slot);
                }
            }
        }
        self.finalizers.extend(removed);
    }

    fn finish_finalizer_gap(&mut self, index: usize) {
        if self.finalizers[index].gaps.len() % 2 == 1 {
            let pc = self.code.len() as u32;
            self.finalizers[index].gaps.push(pc);
        }
    }

    fn unwind_finalizers(&mut self, target_depth: usize) {
        let len = self.finalizers.len();
        if len <= target_depth {
            return;
        }
        for index in (target_depth..len).rev() {
            self.emit_finalizer_body(index);
        }
    }

    fn end_finalizer_gaps(&mut self, target_depth: usize) {
        let pc = self.code.len() as u32;
        let len = self.finalizers.len();
        for index in (target_depth..len).rev() {
            if self.finalizers[index].gaps.len() % 2 == 1 {
                self.finalizers[index].gaps.push(pc);
            }
        }
    }

    fn type_closure(&self, ty: &JType) -> Vec<JType> {
        let mut out = Vec::new();
        let mut visited: Vec<String> = Vec::new();
        self.collect_type_closure(ty, &mut out, &mut visited);
        out
    }

    fn collect_type_closure(&self, ty: &JType, out: &mut Vec<JType>, visited: &mut Vec<String>) {
        let key = ty.descriptor();
        if visited.iter().any(|entry| entry == &key) {
            return;
        }
        visited.push(key);
        match ty {
            JType::Object(name) => {
                if name == "java/lang/Object" {
                    out.push(ty.clone());
                    return;
                }
                let is_interface = self
                    .program
                    .class_by_internal(name)
                    .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
                    || crate::jdk_lookup::is_interface(name);
                out.push(ty.clone());
                let (super_name, interfaces) =
                    if let Some(class) = self.program.class_by_internal(name) {
                        (class.super_name.clone(), class.interfaces.clone())
                    } else if let Some(info) = crate::jdk_lookup::class_info(name) {
                        (
                            info.super_name.to_string(),
                            info.interfaces.iter().map(|s| (*s).to_string()).collect(),
                        )
                    } else {
                        ("java/lang/Object".into(), Vec::new())
                    };
                // For interfaces, defer Object until after superinterfaces to
                // mirror javac's closure ordering of specific interfaces first.
                if !is_interface && !super_name.is_empty() && super_name != name.as_str() {
                    self.collect_type_closure(&JType::Object(super_name), out, visited);
                }
                for interface in interfaces {
                    if interface != name.as_str() {
                        self.collect_type_closure(&JType::Object(interface), out, visited);
                    }
                }
                if is_interface {
                    self.collect_type_closure(
                        &JType::Object("java/lang/Object".into()),
                        out,
                        visited,
                    );
                }
            }
            JType::Array(_) => {
                out.push(ty.clone());
                out.push(JType::Object("java/io/Serializable".into()));
                out.push(JType::Object("java/lang/Cloneable".into()));
                out.push(JType::Object("java/lang/Object".into()));
            }
            _ => out.push(ty.clone()),
        }
    }

    fn common_supertype_candidates(&self, types: &[JType]) -> Vec<JType> {
        let Some(first) = types.first() else {
            return alloc::vec![JType::Object("java/lang/Object".into())];
        };
        if types.len() == 1 {
            return alloc::vec![first.clone()];
        }
        if types.iter().all(|ty| ty == first) {
            return alloc::vec![first.clone()];
        }
        for candidate in types {
            if types
                .iter()
                .all(|ty| ty == candidate || self.program.is_assignable(ty, candidate))
            {
                return alloc::vec![candidate.clone()];
            }
        }
        if types.iter().all(|ty| matches!(ty, JType::Array(_))) {
            let elements: Vec<JType> = types
                .iter()
                .map(|ty| match ty {
                    JType::Array(element) => element.as_ref().clone(),
                    other => other.clone(),
                })
                .collect();
            if elements.iter().all(|ty| ty == &elements[0]) {
                return alloc::vec![first.clone()];
            }
            if elements.iter().any(|ty| !ty.is_reference()) {
                return alloc::vec![JType::Object("java/io/Serializable".into())];
            }
            let element = self
                .common_supertype_candidates(&elements)
                .into_iter()
                .next()
                .unwrap_or_else(|| JType::Object("java/lang/Object".into()));
            return alloc::vec![JType::Array(Box::new(element))];
        }
        let first_closure = self.type_closure(first);
        let other_closures: Vec<Vec<JType>> =
            types[1..].iter().map(|ty| self.type_closure(ty)).collect();
        let common: Vec<JType> = first_closure
            .into_iter()
            .filter(|candidate| {
                other_closures
                    .iter()
                    .all(|closure| closure.iter().any(|ty| ty == candidate))
            })
            .collect();
        if common.is_empty() {
            return alloc::vec![JType::Object("java/lang/Object".into())];
        }
        let minimal: Vec<JType> = common
            .iter()
            .filter(|candidate| {
                !common.iter().any(|other| {
                    other != *candidate && self.program.is_assignable(other, candidate)
                })
            })
            .cloned()
            .collect();
        let minimal = if minimal.is_empty() { common } else { minimal };
        let is_interface = |ty: &JType| match ty {
            JType::Object(name) => {
                self.program
                    .class_by_internal(name)
                    .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
                    || crate::jdk_lookup::is_interface(name)
            }
            _ => false,
        };
        let mut ordered: Vec<JType> = minimal
            .iter()
            .filter(|ty| !is_interface(ty))
            .cloned()
            .collect();
        ordered.extend(minimal.into_iter().filter(|ty| is_interface(ty)));
        if ordered.is_empty() {
            alloc::vec![JType::Object("java/lang/Object".into())]
        } else {
            ordered
        }
    }

    fn common_supertype_of(&self, types: &[JType]) -> JType {
        self.common_supertype_candidates(types)
            .into_iter()
            .next()
            .unwrap_or_else(|| JType::Object("java/lang/Object".into()))
    }

    fn push_split_handlers_multi(
        &mut self,
        start_pc: u32,
        end_pc: u32,
        gaps: &[u32],
        handler: usize,
        catch_indices: &[u16],
    ) {
        let push_segment = |start: u32, end: u32, pending: &mut Vec<PendingHandler>| {
            for &catch_index in catch_indices {
                pending.push(PendingHandler {
                    start,
                    end,
                    handler,
                    catch_index,
                });
            }
        };
        let mut start = start_pc;
        let mut index = 0usize;
        while index + 1 < gaps.len() {
            let gap_start = gaps[index];
            let gap_end = gaps[index + 1];
            if gap_start > start && gap_start <= end_pc {
                let mut pending = core::mem::take(&mut self.pending_handlers);
                push_segment(start, gap_start.min(end_pc), &mut pending);
                self.pending_handlers = pending;
            }
            start = gap_end;
            index += 2;
        }
        if start < end_pc {
            let mut pending = core::mem::take(&mut self.pending_handlers);
            push_segment(start, end_pc, &mut pending);
            self.pending_handlers = pending;
        }
    }

    #[allow(dead_code)]
    fn push_split_handlers(
        &mut self,
        start_pc: u32,
        end_pc: u32,
        gaps: &[u32],
        handler: usize,
        catch_index: u16,
    ) {
        let mut start = start_pc;
        let mut index = 0usize;
        while index + 1 < gaps.len() {
            let gap_start = gaps[index];
            let gap_end = gaps[index + 1];
            if gap_start > start && gap_start <= end_pc {
                self.pending_handlers.push(PendingHandler {
                    start,
                    end: gap_start.min(end_pc),
                    handler,
                    catch_index,
                });
            }
            start = gap_end;
            index += 2;
        }
        if start < end_pc {
            self.pending_handlers.push(PendingHandler {
                start,
                end: end_pc,
                handler,
                catch_index,
            });
        }
    }

    fn scan_block_refs(&mut self, block: &Block, out: &mut Vec<String>) {
        self.push_scope();
        for statement in &block.statements {
            self.scan_stmt_refs(statement, out);
        }
        self.pop_scope();
    }

    fn scan_stmt_refs(&mut self, statement: &Stmt, out: &mut Vec<String>) {
        match statement {
            Stmt::Block(block) => self.scan_block_refs(block, out),
            Stmt::LocalVar {
                ty, declarations, ..
            } => {
                for declaration in declarations {
                    if let Some(init) = &declaration.init {
                        self.scan_expr_refs(init, out);
                    }
                    let mut declared = ty.clone();
                    for _ in 0..declaration.dims {
                        declared = JType::Array(Box::new(declared));
                    }
                    self.declare_local(&declaration.name, declared, 0, 0);
                }
            }
            Stmt::Expr { expr, .. } => self.scan_expr_refs(expr, out),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.scan_expr_refs(value, out);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_expr_refs(cond, out);
                if self.eval_const_int(cond).is_some() {
                    self.scan_const_field_refs(cond, out);
                }
                self.scan_stmt_refs(then_branch, out);
                if let Some(branch) = else_branch {
                    self.scan_stmt_refs(branch, out);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.scan_expr_refs(cond, out);
                self.scan_stmt_refs(body, out);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.scan_stmt_refs(body, out);
                self.scan_expr_refs(cond, out);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.push_scope();
                for stmt in init {
                    self.scan_stmt_refs(stmt, out);
                }
                if let Some(cond) = cond {
                    self.scan_expr_refs(cond, out);
                }
                for expr in update {
                    self.scan_expr_refs(expr, out);
                }
                self.scan_stmt_refs(body, out);
                self.pop_scope();
            }
            Stmt::EnhancedFor {
                var_name,
                var_ty,
                iterable,
                body,
                ..
            } => {
                self.scan_expr_refs(iterable, out);
                self.push_scope();
                self.declare_local(var_name, var_ty.clone(), 0, 0);
                self.scan_stmt_refs(body, out);
                self.pop_scope();
            }
            Stmt::Throw { value, .. } => self.scan_expr_refs(value, out),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                ..
            } => {
                self.push_scope();
                for resource in resources {
                    if let Some(init) = &resource.init {
                        self.scan_expr_refs(init, out);
                    }
                    if let Some(name) = &resource.name {
                        let ty = resource
                            .ty
                            .clone()
                            .unwrap_or_else(|| JType::Object("java/lang/Object".into()));
                        self.declare_local(name, ty, 0, 0);
                    }
                }
                self.scan_block_refs(body, out);
                for clause in catches {
                    self.push_scope();
                    self.declare_local(&clause.name, clause.ty.clone(), 0, 0);
                    self.scan_block_refs(&clause.body, out);
                    self.pop_scope();
                }
                if let Some(block) = finally {
                    self.scan_block_refs(block, out);
                }
                self.pop_scope();
            }
            Stmt::Switch {
                selector, cases, ..
            } => {
                self.scan_expr_refs(selector, out);
                for case in cases {
                    for label in case.labels.iter().flatten() {
                        self.scan_expr_refs(label, out);
                    }
                    for stmt in &case.statements {
                        self.scan_stmt_refs(stmt, out);
                    }
                }
            }
            Stmt::Assert { cond, message, .. } => {
                self.scan_expr_refs(cond, out);
                if let Some(message) = message {
                    self.scan_expr_refs(message, out);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
        }
    }

    fn scan_const_field_refs(&self, expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_const_field_refs(lhs, out);
                self.scan_const_field_refs(rhs, out);
            }
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.scan_const_field_refs(expr, out);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_const_field_refs(cond, out);
                self.scan_const_field_refs(then_expr, out);
                self.scan_const_field_refs(else_expr, out);
            }
            Expr::Field { receiver, .. } => {
                if let JType::Object(name) = self.expr_type(receiver) {
                    if !name.is_empty() {
                        out.push(name);
                    }
                }
            }
            Expr::Name(name, _) => {
                if let Some(field) = self.lookup_field_in_current(name)
                    && !field.owner.is_empty()
                {
                    out.push(field.owner);
                }
            }
            _ => {}
        }
    }

    fn scan_expr_refs(&mut self, expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_expr_refs(lhs, out);
                self.scan_expr_refs(rhs, out);
            }
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.scan_expr_refs(expr, out);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr_refs(cond, out);
                if self.eval_const_int(cond).is_some() {
                    self.scan_const_field_refs(cond, out);
                }
                self.scan_expr_refs(then_expr, out);
                self.scan_expr_refs(else_expr, out);
            }
            Expr::Assign { lhs, rhs, .. } => {
                self.scan_expr_refs(lhs, out);
                self.scan_expr_refs(rhs, out);
            }
            Expr::Field { receiver, .. } => {
                self.scan_expr_refs(receiver, out);
            }
            Expr::Name(name, _) => {
                if self.active_local(name).is_some() {
                    return;
                }
                if let Some(field) = self.lookup_field_in_current(name)
                    && field.flags & 0x0010 != 0
                    && field.constant.is_some()
                    && field.owner != self.class.internal_name
                    && !is_subtype(
                        &JType::Object(self.class.internal_name.clone()),
                        &JType::Object(field.owner.clone()),
                        &self.program.classes,
                    )
                {
                    out.push(field.owner);
                }
            }
            Expr::Call { callee, args, .. } => {
                self.scan_expr_refs(callee, out);
                for arg in args {
                    self.scan_expr_refs(arg, out);
                }
            }
            Expr::New { receiver, args, .. } => {
                if let Some(receiver) = receiver {
                    self.scan_expr_refs(receiver, out);
                }
                for arg in args {
                    self.scan_expr_refs(arg, out);
                }
            }
            Expr::NewArray { dims, init, .. } => {
                for dim in dims.iter().flatten() {
                    self.scan_expr_refs(dim, out);
                }
                if let Some(items) = init {
                    for item in items {
                        self.scan_expr_refs(item, out);
                    }
                }
            }
            Expr::ArrayAccess { array, index, .. } => {
                self.scan_expr_refs(array, out);
                self.scan_expr_refs(index, out);
            }
            Expr::ArrayInit { elements, .. } => {
                for element in elements {
                    self.scan_expr_refs(element, out);
                }
            }
            Expr::Instanceof { value, .. } => self.scan_expr_refs(value, out),
            _ => {}
        }
    }

    fn emit_constructor(&mut self) {
        let body = self.method.body.clone().unwrap_or(Block {
            statements: Vec::new(),
            line: self.method.line,
            closing_line: self.method.line,
        });
        let mut statements = body.statements.clone();
        let mut explicit_call_emitted = false;
        let call_position = statements
            .iter()
            .position(|statement| constructor_call(statement).is_some());
        if let Some(position) = call_position {
            let (is_this, args_ref, qualifier_ref) =
                constructor_call(&statements[position]).unwrap();
            let args = args_ref.to_vec();
            let qualifier = qualifier_ref.cloned();
            let call_line = first_line(&statements[position]);
            if position > 0 {
                self.emit_statements_no_scope(&statements[..position]);
            }
            if !is_this {
                self.emit_captured_prologue(body.line);
            }
            if !is_this && self.class.outer_field.is_some() {
                self.emit_outer_prologue(body.line);
            }
            // Emit explicit super(...) / this(...) at the call line.
            self.set_line(call_line);
            self.emit_op(0x2a); // aload_0
            self.push_stack(self.current_this_vtype());
            let target_owner = if is_this {
                self.class.internal_name.clone()
            } else {
                self.class.super_name.clone()
            };
            let target_outer_ty = self
                .program
                .class_by_internal(&target_owner)
                .and_then(|class| class.outer_field.as_ref().and_then(|_| class.outer.clone()));
            let mut arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
            if let Some(outer_ty) = &target_outer_ty {
                arg_types.insert(0, JType::Object(outer_ty.clone()));
                if let Some(qualifier) = &qualifier {
                    self.emit_expr_as(qualifier, &JType::Object(outer_ty.clone()));
                    self.emit_op(0x59);
                    if let Some(top) = self.stack.last() {
                        self.push_stack(top.clone());
                    }
                    let require = self.pool.methodref(
                        "java/util/Objects",
                        "requireNonNull",
                        "(Ljava/lang/Object;)Ljava/lang/Object;",
                    );
                    self.pop_stack();
                    self.emit_u2(0xb8, require);
                    self.push_stack(VType::Object("java/lang/Object".into()));
                    self.pop_stack();
                    self.emit_op(0x57);
                } else if !self.emit_enclosing_instance(outer_ty) {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
            } else if let Some(qualifier) = &qualifier {
                self.emit_expr_void(qualifier);
            }
            let target_caps: Vec<crate::model::CaptureVar> = self
                .program
                .class_by_internal(&target_owner)
                .map(|class| class.captured_vars.clone())
                .unwrap_or_default();
            for cap in &target_caps {
                arg_types.push(cap.ty.clone());
            }
            let method_info = self
                .program
                .resolve_constructor(&target_owner, &arg_types)
                .or_else(|| {
                    external_method_info(self.program, &target_owner, "<init>", &arg_types, false)
                });
            let descriptor = method_info.as_ref().map_or_else(
                || make_ctor_descriptor(&arg_types),
                |info| info.descriptor.clone(),
            );
            let user_params: Vec<JType> = method_info
                .as_ref()
                .map(|m| {
                    let start = usize::from(target_outer_ty.is_some() && !m.params.is_empty());
                    let end = m.params.len().saturating_sub(target_caps.len());
                    m.params[start.min(end)..end].to_vec()
                })
                .unwrap_or_default();
            let pack_varargs = self.should_pack_varargs(method_info.as_ref(), &args, &user_params);
            self.emit_invocation_args(
                &args,
                Some(&user_params),
                pack_varargs,
                method_info
                    .as_ref()
                    .is_some_and(|info| info.varargs_generic),
                &[],
                None,
            );
            if !target_caps.is_empty() {
                let line = call_line;
                for cap in &target_caps {
                    if let Some((slot, ty)) = self.constructor_capture_param_slot(&cap.origin) {
                        self.emit_load(&ty, slot);
                    } else {
                        let value_expr = Expr::Name(cap.source.clone(), line);
                        self.emit_expr_as(&value_expr, &cap.ty);
                    }
                }
            }
            let methodref = self.pool.methodref(&target_owner, "<init>", &descriptor);
            let pop_args = descriptor_param_count(&descriptor);
            for _ in 0..=pop_args {
                self.pop_stack();
            }
            self.emit_u2(0xb7, methodref);
            self.this_initialized = true;
            self.this_init_pc = Some(self.code.len() as u32);
            explicit_call_emitted = true;
            let remaining = statements[position + 1..].to_vec();
            if is_this {
                // this(...) replaces field initialization.
                self.emit_constructor_body(&remaining, body.closing_line);
                return;
            }
            statements = remaining;
        }
        if !explicit_call_emitted {
            self.emit_captured_prologue(body.line);
            if self.class.outer_field.is_some() {
                self.emit_outer_prologue(body.line);
            }
            self.set_line(body.line);
            if self.class.flags & crate::model::ACC_ENUM != 0 {
                self.emit_op(0x2a); // aload_0
                self.push_stack(self.current_this_vtype());
                let string_ty = JType::Object("java/lang/String".into());
                self.emit_load(&string_ty, 1);
                self.emit_load(&JType::Int, 2);
                let methodref =
                    self.pool
                        .methodref("java/lang/Enum", "<init>", "(Ljava/lang/String;I)V");
                self.pop_stack();
                self.pop_stack();
                self.pop_stack();
                self.emit_u2(0xb7, methodref);
            } else {
                self.emit_op(0x2a); // aload_0
                self.push_stack(self.current_this_vtype());
                let super_class = self
                    .program
                    .class_by_internal(&self.class.super_name)
                    .cloned();
                let super_outer_ty = super_class
                    .as_ref()
                    .and_then(|class| class.outer_field.as_ref().and_then(|_| class.outer.clone()));
                let super_caps: Vec<crate::model::CaptureVar> = super_class
                    .as_ref()
                    .map(|class| class.captured_vars.clone())
                    .unwrap_or_default();
                let mut super_arg_types: Vec<JType> = Vec::new();
                if let Some(super_outer) = super_outer_ty {
                    super_arg_types.push(JType::Object(super_outer.clone()));
                    if !self.emit_enclosing_instance(&super_outer) {
                        self.emit_op(0x2a);
                        self.push_stack(self.current_this_vtype());
                    }
                }
                self.emit_arguments(&[], None);
                if !super_caps.is_empty() {
                    for cap in &super_caps {
                        super_arg_types.push(cap.ty.clone());
                        if let Some((slot, ty)) = self.constructor_capture_param_slot(&cap.origin) {
                            self.emit_load(&ty, slot);
                        } else {
                            let value_expr = Expr::Name(cap.source.clone(), body.line);
                            self.emit_expr_as(&value_expr, &cap.ty);
                        }
                    }
                }
                let descriptor = self
                    .program
                    .resolve_constructor(&self.class.super_name, &super_arg_types)
                    .map_or_else(
                        || {
                            let mut desc = String::from("(");
                            for ty in &super_arg_types {
                                desc.push_str(&ty.descriptor());
                            }
                            desc.push_str(")V");
                            desc
                        },
                        |info| info.descriptor,
                    );
                let methodref = self
                    .pool
                    .methodref(&self.class.super_name, "<init>", &descriptor);
                for _ in 0..=super_arg_types.len() {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
            }
            self.this_initialized = true;
            self.this_init_pc = Some(self.code.len() as u32);
        }
        // Instance field initializers and initializer blocks are not in the
        // constructor parameter scope.
        let previous_floor = self.local_visibility_floor;
        self.local_visibility_floor = self.locals.len();
        self.in_instance_init = true;
        for item in &self.class.instance_init {
            self.emit_init_item(item, false);
        }
        self.in_instance_init = false;
        self.local_visibility_floor = previous_floor;
        self.emit_constructor_body(&statements, body.closing_line);
    }

    fn emit_constructor_body(&mut self, statements: &[Stmt], closing_line: u32) {
        self.emit_statements_no_scope(statements);
        if self.reachable {
            self.set_line(closing_line);
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }

    fn emit_clinit(&mut self) {
        if self.class.has_assertions {
            if self.class.flags & crate::model::ACC_INTERFACE != 0 {
                if let Some(owner) = self.class.assertions_disabled_owner.clone() {
                    self.set_line(self.class.start_line);
                    let field = self.pool.fieldref(&owner, "$assertionsDisabled", "Z");
                    self.emit_u2(0xb2, field);
                    self.push_stack(VType::Int);
                    self.pop_stack();
                    let end_label = self.new_label();
                    self.emit_branch(0x99, end_label);
                    self.place_label(end_label);
                }
            } else {
                self.set_line(self.class.start_line);
                let status_class = self
                    .class
                    .assertions_status_class
                    .clone()
                    .unwrap_or_else(|| self.program.top_root(&self.class.internal_name));
                let class_index = self.pool.class(&status_class);
                self.emit_ldc(class_index);
                self.push_stack(VType::Object("java/lang/Class".into()));
                let desired =
                    self.pool
                        .methodref("java/lang/Class", "desiredAssertionStatus", "()Z");
                self.pop_stack();
                self.emit_u2(0xb6, desired);
                self.push_stack(VType::Int);
                self.pop_stack();
                let false_label = self.new_label();
                let put_label = self.new_label();
                self.emit_branch(0x9a, false_label);
                self.emit_op(0x04);
                self.push_stack(VType::Int);
                self.emit_goto(put_label);
                self.place_label(false_label);
                self.emit_op(0x03);
                self.push_stack(VType::Int);
                self.place_label(put_label);
                let field =
                    self.pool
                        .fieldref(&self.class.internal_name, "$assertionsDisabled", "Z");
                self.pop_stack();
                self.emit_u2(0xb3, field);
            }
        }
        let is_enum = self.class.flags & crate::model::ACC_ENUM != 0;
        if is_enum {
            let class_name = self.class.internal_name.clone();
            let enum_ty = JType::Object(class_name.clone());
            let string_ty = JType::Object("java/lang/String".into());
            let constants = self.class.enum_constants.clone();
            for (ordinal, constant) in constants.iter().enumerate() {
                self.set_line(constant.line);
                let class_index = self.pool.class(&class_name);
                self.emit_u2(0xbb, class_index);
                self.push_stack(VType::Object(class_name.clone()));
                self.emit_op(0x59);
                self.push_stack(VType::Object(class_name.clone()));
                let name_index = self.pool.string(&constant.name);
                self.emit_ldc(name_index);
                self.push_stack(VType::Object("java/lang/String".into()));
                self.emit_int(ordinal as i32);
                let mut arg_types = alloc::vec![string_ty.clone(), JType::Int];
                arg_types.extend(constant.args.iter().map(|arg| self.expr_type(arg)));
                let ctor = self.program.resolve_constructor(&class_name, &arg_types);
                let descriptor = ctor.as_ref().map_or_else(
                    || make_ctor_descriptor(&arg_types),
                    |info| info.descriptor.clone(),
                );
                let enum_caps = self
                    .program
                    .class_by_internal(&class_name)
                    .map_or(0, |class| class.captured_vars.len());
                let user_params: Vec<JType> = ctor
                    .as_ref()
                    .map(|info| {
                        let start = 2.min(info.params.len());
                        let end = info.params.len().saturating_sub(enum_caps);
                        info.params[start.min(end)..end].to_vec()
                    })
                    .unwrap_or_default();
                let pack_varargs =
                    self.should_pack_varargs(ctor.as_ref(), &constant.args, &user_params);
                self.emit_invocation_args(
                    &constant.args,
                    Some(&user_params),
                    pack_varargs,
                    ctor.as_ref().is_some_and(|info| info.varargs_generic),
                    &[],
                    None,
                );
                let methodref = self.pool.methodref(&class_name, "<init>", &descriptor);
                let pop_args = descriptor_param_count(&descriptor);
                for _ in 0..=pop_args {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Object(class_name.clone());
                }
                let field_descriptor = format!("L{class_name};");
                let field = self
                    .pool
                    .fieldref(&class_name, &constant.name, &field_descriptor);
                self.pop_stack();
                self.emit_u2(0xb3, field);
            }
            let _ = enum_ty;
        }
        for item in &self.class.static_init {
            self.emit_init_item(item, true);
        }
        if is_enum {
            let class_name = self.class.internal_name.clone();
            let array_descriptor = format!("[L{class_name};");
            self.set_line(self.class.start_line);
            let values =
                self.pool
                    .methodref(&class_name, "$values", &format!("(){array_descriptor}"));
            self.emit_u2(0xb8, values);
            self.push_stack(VType::Object(array_descriptor.clone()));
            let field = self.pool.fieldref(
                &class_name,
                &self.enum_values_field_name(),
                &array_descriptor,
            );
            self.pop_stack();
            self.emit_u2(0xb3, field);
        }
        if self.reachable {
            let end_line = self
                .class
                .static_init
                .last()
                .map_or(self.class.start_line, |item| match item {
                    InitItem::Field { line, .. } => *line,
                    InitItem::Block(block) => block.closing_line,
                });
            self.set_line(end_line);
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }

    fn emit_init_item(&mut self, item: &InitItem, is_static: bool) {
        self.call_generic_cache.borrow_mut().clear();
        match item {
            InitItem::Field {
                name,
                ty,
                expr,
                line,
            } => {
                self.set_line(*line);
                if !is_static {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
                let receiver_gtype = if is_static {
                    GType::object(&self.class.internal_name)
                } else {
                    self.self_gtype()
                };
                let field_gtype = self.field_gtype_from(
                    &self.class.internal_name,
                    name,
                    ty,
                    Some(&receiver_gtype),
                );
                let saved_expected = self.expected_gtype.clone();
                if matches!(expr, Expr::Call { .. }) {
                    self.expected_gtype = Some(field_gtype);
                }
                self.emit_expr_as(expr, ty);
                self.expected_gtype = saved_expected;
                let fieldref =
                    self.pool
                        .fieldref(&self.class.internal_name, name, &ty.descriptor());
                if is_static {
                    self.pop_stack();
                    self.emit_u2(0xb3, fieldref);
                } else {
                    self.pop_stack(); // value
                    self.pop_stack(); // receiver
                    self.emit_u2(0xb5, fieldref);
                }
            }
            InitItem::Block(block) => {
                self.emit_block(block);
            }
        }
    }

    fn finish(mut self) -> CompiledMethod {
        let code_len = self.code.len() as u32;
        if self.locals.iter().any(|local| local.end.is_none()) {
            self.end_all_locals();
        }
        // Resolve branch targets, following goto chains like javac Code.resolve.
        let resolve_goto_target = |mut target: u32, code: &[u8], code_len: u32| -> u32 {
            let mut guard = 0;
            while target < code.len() as u32 && guard < 64 {
                guard += 1;
                if code[target as usize] != 0xa7 {
                    break;
                }
                let rel = i16::from_be_bytes([code[target as usize + 1], code[target as usize + 2]])
                    as i64;
                let next = target as i64 + rel;
                if next < 0 || next as u32 >= code_len {
                    break;
                }
                target = next as u32;
            }
            target
        };
        // First give every jump its direct label offset so goto chains can
        // be followed using the actual instruction bytes.
        for fixup in &self.fixups {
            let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
            let offset = (target - fixup.branch_pc as i32) as i16;
            let bytes = offset.to_be_bytes();
            self.code[fixup.position] = bytes[0];
            self.code[fixup.position + 1] = bytes[1];
        }
        let chain_gotos: Vec<u32> = self
            .fixups
            .iter()
            .filter(|fixup| {
                if fixup.no_chain || self.code.get(fixup.branch_pc as usize).copied() != Some(0xa7)
                {
                    return false;
                }
                if fixup.break_goto || fixup.switch_break || fixup.chain_follow {
                    return true;
                }
                self.fixups.iter().any(|other| {
                    other.no_chain
                        && self.code.get(other.branch_pc as usize).copied() == Some(0xa7)
                        && other.branch_pc + 3 == fixup.branch_pc
                })
            })
            .map(|fixup| fixup.branch_pc)
            .collect();
        let resolve_target = |mut target: u32| -> u32 {
            loop {
                if !chain_gotos.contains(&target) {
                    break;
                }
                let next = resolve_goto_target(target, &self.code, code_len);
                if next == target {
                    break;
                }
                target = next;
            }
            target
        };
        let fixup_targets: Vec<u32> = self
            .fixups
            .iter()
            .map(|fixup| {
                let target = self.labels[fixup.label].offset.unwrap_or(code_len);
                if !fixup.no_chain {
                    resolve_target(target)
                } else {
                    target
                }
            })
            .collect();
        // Remove gotos to the immediately following instruction, iterating so
        // chains of gotos to the same target collapse like javac's compaction.
        let mut removals: Vec<u32> = Vec::new();
        loop {
            let remap = |pc: u32, removals: &[u32]| -> u32 {
                let before = removals.iter().filter(|&&r| r < pc).count() as u32;
                pc - before * 3
            };
            let mut changed = false;
            for (index, fixup) in self.fixups.iter().enumerate() {
                if self.code.get(fixup.branch_pc as usize).copied() != Some(0xa7)
                    || removals.contains(&fixup.branch_pc)
                    || fixup.switch_break
                {
                    continue;
                }
                let new_pc = remap(fixup.branch_pc, &removals);
                let new_target = remap(fixup_targets[index], &removals);
                if new_target == new_pc + 3 {
                    if self
                        .switch_fixups
                        .iter()
                        .any(|switch| switch.switch_pc > fixup.branch_pc)
                    {
                        continue;
                    }
                    let shared_branch = fixup.break_goto
                        && self.fixups.iter().enumerate().any(|(other_index, other)| {
                            other_index != index
                                && self.code.get(other.branch_pc as usize).copied() != Some(0xa7)
                                && fixup_targets[other_index] == fixup_targets[index]
                        });
                    if shared_branch {
                        continue;
                    }
                    removals.push(fixup.branch_pc);
                    changed = true;
                }
            }
            removals.sort_unstable();
            if !changed {
                break;
            }
        }
        // Remove gotos that became unreachable after branch retargeting:
        // a goto immediately following another goto with no remaining
        // reference to its position is dead code.
        loop {
            let mut targets: Vec<u32> = Vec::new();
            for (index, fixup) in self.fixups.iter().enumerate() {
                if self.code.get(fixup.branch_pc as usize).copied() == Some(0xa7)
                    && fixup.branch_pc == fixup_targets[index]
                {
                    continue;
                }
                targets.push(fixup_targets[index]);
            }
            for fixup in &self.switch_fixups {
                if let Some(offset) = self.labels[fixup.label].offset {
                    targets.push(offset);
                }
            }
            for handler in &self.pending_handlers {
                if let Some(offset) = self.labels[handler.handler].offset {
                    targets.push(offset);
                }
            }
            let mut dead: Vec<u32> = Vec::new();
            for (index, fixup) in self.fixups.iter().enumerate() {
                if self.code.get(fixup.branch_pc as usize).copied() != Some(0xa7)
                    || removals.contains(&fixup.branch_pc)
                {
                    continue;
                }
                let pc = fixup.branch_pc;
                if targets.contains(&pc) {
                    continue;
                }
                let prev_is_goto = self.fixups.iter().enumerate().any(|(other_index, other)| {
                    other_index != index
                        && self.code.get(other.branch_pc as usize).copied() == Some(0xa7)
                        && other.branch_pc + 3 == pc
                        && !removals.contains(&other.branch_pc)
                });
                if prev_is_goto {
                    dead.push(pc);
                }
            }
            if dead.is_empty() {
                break;
            }
            dead.sort_unstable();
            dead.dedup();
            // Extend fixup_targets remapping for newly removed dead gotos by
            // applying immediately alongside existing removals.
            removals.extend(dead);
            removals.sort_unstable();
            removals.dedup();
        }
        if !removals.is_empty() {
            let remap = |pc: u32, removals: &[u32]| -> u32 {
                let before = removals.iter().filter(|&&r| r < pc).count() as u32;
                pc - before * 3
            };
            let mut new_code = Vec::with_capacity(self.code.len());
            let mut cursor = 0usize;
            for &r in &removals {
                let r = r as usize;
                new_code.extend_from_slice(&self.code[cursor..r]);
                cursor = r + 3;
            }
            new_code.extend_from_slice(&self.code[cursor..]);
            self.code = new_code;
            for label in &mut self.labels {
                if let Some(offset) = label.offset.as_mut() {
                    *offset = remap(*offset, &removals);
                }
            }
            let mut kept_fixups = Vec::new();
            for (index, mut fixup) in self.fixups.into_iter().enumerate() {
                if removals.contains(&fixup.branch_pc) {
                    continue;
                }
                fixup.branch_pc = remap(fixup.branch_pc, &removals);
                fixup.position = remap(fixup.position as u32, &removals) as usize;
                let target = remap(fixup_targets[index], &removals);
                let offset = (target as i32 - fixup.branch_pc as i32) as i16;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position] = bytes[0];
                self.code[fixup.position + 1] = bytes[1];
                kept_fixups.push(fixup);
            }
            self.fixups = kept_fixups;
            for fixup in &mut self.switch_fixups {
                fixup.switch_pc = remap(fixup.switch_pc, &removals);
                fixup.position = remap(fixup.position as u32, &removals) as usize;
                let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
                let offset = target - fixup.switch_pc as i32;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position..fixup.position + 4].copy_from_slice(&bytes);
            }
            let mut remapped_lines: Vec<(u32, u32)> = Vec::new();
            for (pc, line) in core::mem::take(&mut self.lines) {
                let pc = remap(pc, &removals);
                if remapped_lines
                    .last()
                    .is_some_and(|(old_pc, _)| *old_pc == pc)
                {
                    remapped_lines.pop();
                }
                if remapped_lines.last().map(|(_, old_line)| *old_line) != Some(line) {
                    remapped_lines.push((pc, line));
                }
            }
            self.lines = remapped_lines;
            for local in &mut self.locals {
                local.start = remap(local.start, &removals);
                if let Some(end) = local.end.as_mut() {
                    *end = remap(*end, &removals);
                }
            }
            for handler in &mut self.pending_handlers {
                handler.start = remap(handler.start, &removals);
                handler.end = remap(handler.end, &removals);
            }
        } else {
            for (index, fixup) in self.fixups.iter_mut().enumerate() {
                let target = fixup_targets[index] as i32;
                let offset = (target - fixup.branch_pc as i32) as i16;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position] = bytes[0];
                self.code[fixup.position + 1] = bytes[1];
            }
            for fixup in &mut self.switch_fixups {
                let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
                let offset = target - fixup.switch_pc as i32;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position..fixup.position + 4].copy_from_slice(&bytes);
            }
        }
        if !removals.is_empty() {
            let remap_uninit = |pc: u16| -> u16 {
                let removed_before = removals.iter().filter(|&&r| r < u32::from(pc)).count() as u16;
                pc.saturating_sub(removed_before * 3)
            };
            for label in &mut self.labels {
                for stack in [label.frame_stack.as_mut(), label.expected_stack.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    for ty in stack {
                        if let VType::Uninitialized(pc) = ty {
                            *pc = remap_uninit(*pc);
                        }
                    }
                }
            }
        }
        let code_len = self.code.len() as u32;
        // Build stack map frames for actual branch/switch/handler targets and
        // explicit loop entry points.
        let mut target_offsets: alloc::collections::BTreeSet<u32> =
            alloc::collections::BTreeSet::new();
        for fixup in &self.fixups {
            let off = i16::from_be_bytes([self.code[fixup.position], self.code[fixup.position + 1]])
                as i32;
            target_offsets.insert((fixup.branch_pc as i32 + off) as u32);
        }
        for fixup in &self.switch_fixups {
            let off = i32::from_be_bytes([
                self.code[fixup.position],
                self.code[fixup.position + 1],
                self.code[fixup.position + 2],
                self.code[fixup.position + 3],
            ]);
            target_offsets.insert((fixup.switch_pc as i32 + off) as u32);
        }
        for handler in &self.pending_handlers {
            if let Some(offset) = self.labels[handler.handler].offset {
                target_offsets.insert(offset);
            }
        }
        let mut frame_labels: Vec<(u32, Vec<VType>, Vec<VType>)> = Vec::new();
        for label in &self.labels {
            if !label.frame_needed && !label.referenced {
                continue;
            }
            let Some(offset) = label.offset else {
                continue;
            };
            if !label.frame_needed && !target_offsets.contains(&offset) {
                continue;
            }
            let stack = label.frame_stack.clone().unwrap_or_default();
            let locals = match &label.frame_defined {
                Some(defined) => self.frame_locals_with_defined(defined, offset),
                None => self.frame_locals_at(offset),
            };
            frame_labels.push((offset, locals, stack));
        }
        frame_labels.sort_by_key(|(offset, _, _)| *offset);
        frame_labels.dedup_by_key(|(offset, _, _)| *offset);
        let frames = frame_labels
            .into_iter()
            .map(|(offset, locals, stack)| StackMapFrame {
                offset: offset as u16,
                locals,
                stack,
            })
            .collect();
        let mut local_vars: Vec<CompiledLocalVar> = self
            .locals
            .iter()
            .filter(|local| !local.is_constant)
            .map(|local| {
                let end = local.end.unwrap_or(code_len);
                CompiledLocalVar {
                    name: local.name.clone(),
                    descriptor: local.ty.descriptor(),
                    start: local.start as u16,
                    length: end.saturating_sub(local.start) as u16,
                    slot: local.slot,
                }
            })
            .collect();
        local_vars.sort_by(|left, right| {
            (left.start + left.length)
                .cmp(&(right.start + right.length))
                .then_with(|| left.slot.cmp(&right.slot))
                .then_with(|| left.start.cmp(&right.start))
        });
        let line_table = self
            .lines
            .into_iter()
            .map(|(pc, line)| (pc as u16, line.min(u32::from(u16::MAX)) as u16))
            .collect();
        let mut initial_locals = Vec::new();
        if self.method.flags & ACC_STATIC == 0 {
            if self.method.is_constructor {
                initial_locals.push(VType::UninitializedThis);
            } else {
                initial_locals.push(VType::Object(self.class.internal_name.clone()));
            }
        }
        for param in &self.method.params {
            initial_locals.push(VType::from_jtype(&param.ty));
        }
        let mut exception_table: Vec<(u16, u16, u16, u16)> = self
            .pending_handlers
            .iter()
            .map(|handler| {
                let start = handler.start as u16;
                let end = handler.end as u16;
                let target = self.labels[handler.handler].offset.unwrap_or(0) as u16;
                (start, end, target, handler.catch_index)
            })
            .collect();
        // Mirror javac Code.compressCatchTable.
        let handler_pcs: Vec<u16> = exception_table.iter().map(|entry| entry.2).collect();
        exception_table.retain(|entry| {
            let (start, end, _, _) = *entry;
            !(start == end || (start == end.wrapping_sub(1) && handler_pcs.contains(&start)))
        });
        CompiledMethod {
            name: self.method.name.clone(),
            descriptor: self.method.descriptor.clone(),
            flags: self.method.flags,
            max_stack: self.max_stack,
            max_locals: self.max_locals,
            code: self.code,
            line_table,
            local_vars,
            frames,
            param_names: self
                .method
                .params
                .iter()
                .map(|param| param.name.clone())
                .collect(),
            initial_locals,
            signature: self.method.signature.clone(),
            throws: self.method.throws.clone(),
            annotations: self.method.annotations.clone(),
            invisible_annotations: self.method.invisible_annotations.clone(),
            deprecated: self.method.deprecated,
            annotation_default: self.method.annotation_default.clone(),
            param_synthetic: self
                .method
                .params
                .iter()
                .map(|param| param.synthetic)
                .collect(),
            param_synthetic_flags: self
                .method
                .params
                .iter()
                .map(|param| param.synthetic_flags)
                .collect(),
            param_flags: self
                .method
                .params
                .iter()
                .map(|param| param.param_flags)
                .collect(),
            param_annotations: self
                .method
                .params
                .iter()
                .map(|param| param.annotations.clone())
                .collect(),
            param_invisible_annotations: self
                .method
                .params
                .iter()
                .map(|param| param.invisible_annotations.clone())
                .collect(),
            exception_table,
        }
    }

    fn frame_locals_with_defined(&self, defined: &[bool], pc: u32) -> Vec<VType> {
        let mut entries: Vec<&LocalVarInfo> = self
            .locals
            .iter()
            .filter(|local| {
                let end = local.end.unwrap_or(u32::MAX);
                !local.is_constant
                    && local.start <= pc
                    && pc < end
                    && defined.get(local.slot as usize).copied().unwrap_or(false)
            })
            .collect();
        entries.sort_by_key(|local| local.slot);
        let mut result = Vec::new();
        let mut expected_slot = 0u16;
        let mut last_slot_taken = 0u16;
        for local in entries {
            let size = local.ty.slots();
            if local.slot < last_slot_taken {
                continue;
            }
            while expected_slot < local.slot {
                result.push(VType::Top);
                expected_slot += 1;
            }
            let mut vtype = VType::from_jtype(&local.ty);
            if local.slot == 0
                && local.name == "this"
                && self.method.is_constructor
                && self.method.flags & ACC_STATIC == 0
            {
                let initialized = self.this_init_pc.is_some_and(|init_pc| pc >= init_pc);
                if !initialized {
                    vtype = VType::UninitializedThis;
                }
            }
            result.push(vtype);
            expected_slot = local.slot + size;
            last_slot_taken = expected_slot;
        }
        result
    }

    fn frame_locals_at(&self, pc: u32) -> Vec<VType> {
        let mut entries: Vec<&LocalVarInfo> = self
            .locals
            .iter()
            .filter(|local| {
                let end = local.end.unwrap_or(u32::MAX);
                !local.is_constant && local.start <= pc && pc < end
            })
            .collect();
        entries.sort_by_key(|local| local.slot);
        let mut result = Vec::new();
        let mut expected_slot = 0u16;
        let mut last_slot_taken = 0u16;
        for local in entries {
            let size = local.ty.slots();
            if local.slot < last_slot_taken {
                continue;
            }
            while expected_slot < local.slot {
                result.push(VType::Top);
                expected_slot += 1;
            }
            let mut vtype = VType::from_jtype(&local.ty);
            if local.slot == 0
                && local.name == "this"
                && self.method.is_constructor
                && self.method.flags & ACC_STATIC == 0
            {
                let initialized = self.this_init_pc.is_some_and(|init_pc| pc >= init_pc);
                if !initialized {
                    vtype = VType::UninitializedThis;
                }
            }
            result.push(vtype);
            expected_slot = local.slot + size;
            last_slot_taken = expected_slot;
            if size == 2 {
                // wide types occupy one verification entry
            }
        }
        result
    }

    // ------------------------------------------------------------------
    // Type resolution
    // ------------------------------------------------------------------

    fn class_internal_for_name(&self, name: &str) -> Option<String> {
        if let Some(class) = self.program.class_by_name(name) {
            return Some(class.internal_name.clone());
        }
        resolve_type_name(
            &self.class.imports,
            &self.class.wildcard_imports,
            &self.class.package,
            &self.class.declared,
            name,
        )
        .or_else(|| {
            if name.starts_with("java/") {
                Some(name.to_string())
            } else {
                None
            }
        })
    }

    fn dotted_name(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Name(name, _) => Some(name.clone()),
            Expr::Field { receiver, name, .. } => {
                let mut base = Self::dotted_name(receiver)?;
                base.push('.');
                base.push_str(name);
                Some(base)
            }
            _ => None,
        }
    }

    fn receiver_class_name(&self, expr: &Expr) -> Option<String> {
        if let Expr::Name(name, _) = expr {
            if self.active_local(name).is_some() {
                return None;
            }
            if self.lookup_field_in_current(name).is_some() {
                return None;
            }
            return self.class_internal_for_name(name);
        }
        if matches!(expr, Expr::Field { .. }) {
            let dotted = Self::dotted_name(expr)?;
            let first = dotted.split('.').next()?;
            if self.active_local(first).is_some() {
                return None;
            }
            if self.lookup_field_in_current(first).is_some() {
                return None;
            }
            let resolved = self.class_internal_for_name(&dotted)?;
            if self.program.class_by_internal(&resolved).is_some()
                || crate::jdk_lookup::class_info(&resolved).is_some()
                || self.class.declared.values().any(|value| value == &resolved)
                || self.class.imports.values().any(|value| {
                    let slash = value.replace('.', "/");
                    slash == resolved || resolved.starts_with(&format!("{slash}$"))
                })
            {
                return Some(resolved);
            }
        }
        None
    }

    fn closest_capture(&self, name: &str) -> Option<&crate::model::CaptureVar> {
        self.class
            .captured_vars
            .iter()
            .filter(|cap| cap.source == name)
            .min_by_key(|cap| cap.distance)
    }

    fn lookup_field_in_current(&self, name: &str) -> Option<FieldInfo> {
        if let Some(field) =
            resolve_field_in_hierarchy(self.program, &self.class.internal_name, name)
        {
            return Some(field);
        }
        if let Some(cap) = self.closest_capture(name) {
            return Some(FieldInfo {
                owner: self.class.internal_name.clone(),
                name: cap.field.clone(),
                ty: cap.ty.clone(),
                flags: crate::model::ACC_FINAL | crate::model::ACC_SYNTHETIC,
                constant: None,
            });
        }
        let mut class_name = self.class.internal_name.clone();
        let mut guard = 0;
        while guard < 32 {
            guard += 1;
            let Some(class) = self.program.class_by_internal(&class_name) else {
                break;
            };
            let Some(outer) = class.outer.clone() else {
                break;
            };
            if let Some(field) = resolve_field_in_hierarchy(self.program, &outer, name) {
                return Some(field);
            }
            class_name = outer;
        }
        self.lookup_static_import_field(name)
            .map(|(field, _)| field)
    }

    fn lookup_static_import_field(&self, name: &str) -> Option<(FieldInfo, String)> {
        if let Some(owner) = self.class.static_imports.get(name) {
            if let Some(mut field) = external_field_info(self.program, owner, name, true)
                .or_else(|| self.program.resolve_field(owner, name))
            {
                field.owner = owner.clone();
                return Some((field, owner.clone()));
            }
        }
        for owner in self.class.static_wildcard_imports.iter().rev() {
            if let Some(mut field) = external_field_info(self.program, owner, name, true)
                .or_else(|| self.program.resolve_field(owner, name))
            {
                field.owner = owner.clone();
                return Some((field, owner.clone()));
            }
        }
        None
    }

    fn lookup_field_chain(&self, name: &str) -> Option<(FieldInfo, Vec<String>)> {
        if let Some(field) =
            resolve_field_in_hierarchy(self.program, &self.class.internal_name, name)
        {
            return Some((field, Vec::new()));
        }
        if let Some(cap) = self.closest_capture(name) {
            return Some((
                FieldInfo {
                    owner: self.class.internal_name.clone(),
                    name: cap.field.clone(),
                    ty: cap.ty.clone(),
                    flags: crate::model::ACC_FINAL | crate::model::ACC_SYNTHETIC,
                    constant: None,
                },
                Vec::new(),
            ));
        }
        let mut class_name = self.class.internal_name.clone();
        let mut chain: Vec<String> = Vec::new();
        let mut guard = 0;
        while guard < 32 {
            guard += 1;
            let class = self.program.class_by_internal(&class_name)?;
            let outer = class.outer.clone()?;
            chain.push(outer.clone());
            if let Some(field) = resolve_field_in_hierarchy(self.program, &outer, name) {
                return Some((field, chain));
            }
            class_name = outer;
        }
        None
    }

    fn emit_captured_prologue(&mut self, line: u32) {
        if self.class.captured_vars.is_empty() {
            return;
        }
        let caps = self.class.captured_vars.clone();
        let base_index = self.method.params.len().saturating_sub(caps.len());
        let mut slot = if self.method.flags & ACC_STATIC != 0 {
            0
        } else {
            1
        };
        for param in &self.method.params[..base_index] {
            slot += param.ty.slots();
        }
        for cap in &caps {
            self.set_line(line);
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            self.emit_load(&cap.ty, slot);
            self.pop_stack();
            self.pop_stack();
            let index =
                self.pool
                    .fieldref(&self.class.internal_name, &cap.field, &cap.ty.descriptor());
            self.emit_u2(0xb5, index);
            slot += cap.ty.slots();
        }
    }

    fn constructor_capture_param_slot(&self, origin: &str) -> Option<(u16, JType)> {
        let caps = &self.class.captured_vars;
        let index = caps.iter().position(|cap| cap.origin == origin)?;
        let base_index = self.method.params.len().saturating_sub(caps.len());
        let mut slot = if self.method.flags & ACC_STATIC != 0 {
            0
        } else {
            1
        };
        for param in &self.method.params[..base_index] {
            slot += param.ty.slots();
        }
        for (position, cap) in caps.iter().enumerate() {
            if position == index {
                return Some((slot, cap.ty.clone()));
            }
            slot += cap.ty.slots();
        }
        None
    }

    fn emit_outer_prologue(&mut self, line: u32) {
        let Some(outer) = self.class.outer.clone() else {
            return;
        };
        let Some(outer_field) = self.class.outer_field.clone() else {
            return;
        };
        self.set_line(line);
        if self.class.needs_outer_field {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
        }
        let outer_ty = JType::Object(outer.clone());
        self.emit_load(&outer_ty, 1);
        self.emit_op(0x59);
        if let Some(top) = self.stack.last() {
            self.push_stack(top.clone());
        }
        let require = self.pool.methodref(
            "java/util/Objects",
            "requireNonNull",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
        );
        self.pop_stack();
        self.emit_u2(0xb8, require);
        self.push_stack(VType::Object("java/lang/Object".into()));
        self.pop_stack();
        self.emit_op(0x57);
        if self.class.needs_outer_field {
            let descriptor = format!("L{outer};");
            let field_index =
                self.pool
                    .fieldref(&self.class.internal_name, &outer_field, &descriptor);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, field_index);
        } else {
            self.pop_stack();
            self.emit_op(0x57);
        }
    }

    fn emit_load_this_at_chain(&mut self, chain: &[String]) -> Option<()> {
        let mut current = self.class.internal_name.clone();
        let mut start = 0usize;
        if self.method.is_constructor
            && !self.in_instance_init
            && let Some(first) = chain.first()
        {
            let ty = JType::Object(first.clone());
            self.emit_load(&ty, 1);
            current = first.clone();
            start = 1;
        } else {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
        }
        for target in &chain[start..] {
            let class = self.program.class_by_internal(&current)?;
            let field_name = class.outer_field.clone()?;
            let descriptor = format!("L{target};");
            let index = self.pool.fieldref(&current, &field_name, &descriptor);
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::Object(target.clone()));
            current = target.clone();
        }
        Some(())
    }

    fn qualified_super_parts(&self, target_name: &str) -> Option<(String, String)> {
        let target = self.class_internal_for_name(target_name)?;
        if let Some(class) = self.program.class_by_internal(&target) {
            let lookup = if class.flags & crate::model::ACC_INTERFACE != 0 {
                target.clone()
            } else {
                class.super_name.clone()
            };
            return Some((target, lookup));
        }
        if let Some(info) = crate::jdk_lookup::class_info(&target) {
            let lookup = if info.is_interface {
                target.clone()
            } else {
                info.super_name.to_string()
            };
            return Some((target, lookup));
        }
        None
    }

    fn is_enclosing_class(&self, target: &str) -> bool {
        let mut current = self.class.outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            if name == target {
                return true;
            }
            current = self
                .program
                .class_by_internal(&name)
                .and_then(|class| class.outer.clone());
        }
        false
    }

    fn emit_enclosing_instance(&mut self, target_outer: &str) -> bool {
        if self.class.internal_name == target_outer {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            return true;
        }
        let mut current = self.class.internal_name.clone();
        let mut chain = Vec::new();
        let mut guard = 0;
        let mut found = false;
        while guard < 32 {
            guard += 1;
            let Some(class) = self.program.class_by_internal(&current).cloned() else {
                break;
            };
            if class.outer_field.is_none() {
                break;
            }
            let Some(outer) = class.outer.clone() else {
                break;
            };
            chain.push(outer.clone());
            if outer == target_outer {
                found = true;
                break;
            }
            current = outer;
        }
        if !found {
            return false;
        }
        self.emit_load_this_at_chain(&chain).is_some()
    }

    fn resolve_field_expr(&self, receiver: &Expr, name: &str) -> Option<FieldInfo> {
        if let Expr::QualifiedSuper(target_name, _) = receiver {
            if let Some((_, lookup)) = self.qualified_super_parts(target_name) {
                return resolve_field_in_hierarchy(self.program, &lookup, name);
            }
        }
        if let Some(class) = self.receiver_class_name(receiver) {
            if class == "java/lang/System" {
                let ty = match name {
                    "out" | "err" => JType::Object("java/io/PrintStream".into()),
                    "in" => JType::Object("java/io/InputStream".into()),
                    _ => return None,
                };
                return Some(FieldInfo {
                    owner: class,
                    name: name.to_string(),
                    ty,
                    flags: ACC_STATIC,
                    constant: None,
                });
            }
            if let Some(field) = resolve_field_in_hierarchy(self.program, &class, name) {
                return Some(field);
            }
            return None;
        }
        let receiver_ty = self.expr_type(receiver);
        match receiver_ty {
            JType::Object(class) => {
                if let Some(field) = resolve_field_in_hierarchy(self.program, &class, name) {
                    return Some(field);
                }
                let receiver_gtype = self.expr_gtype(receiver);
                for candidate in self.gtype_candidates(&receiver_gtype) {
                    if let JType::Object(candidate_name) = candidate {
                        if let Some(field) =
                            resolve_field_in_hierarchy(self.program, &candidate_name, name)
                        {
                            return Some(field);
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn field_site_owner(&self, receiver: &Expr, field: &FieldInfo) -> String {
        if let Some(class) = self.receiver_class_name(receiver) {
            return class;
        }
        match self.expr_type(receiver) {
            JType::Object(class) => class,
            _ => field.owner.clone(),
        }
    }

    fn call_site_owner(&self, callee: &Expr, info: &MethodInfo) -> String {
        match callee {
            Expr::Name(..) => info.owner.clone(),
            Expr::Field { receiver, .. } => {
                if matches!(receiver.as_ref(), Expr::Ternary { .. }) {
                    return info.owner.clone();
                }
                if let Some(class) = self.receiver_class_name(receiver) {
                    class
                } else {
                    match self.expr_type(receiver) {
                        JType::Object(class) => {
                            let is_interface =
                                self.program.class_by_internal(&class).is_some_and(|entry| {
                                    entry.flags & crate::model::ACC_INTERFACE != 0
                                }) || crate::jdk_lookup::is_interface(&class);
                            let capture_receiver = matches!(
                                self.expr_gtype(receiver),
                                GType::Wildcard { .. } | GType::TypeVar(_)
                            );
                            let owner_is_applicable = info.owner == class
                                || self.program.is_assignable(
                                    &JType::Object(class.clone()),
                                    &JType::Object(info.owner.clone()),
                                );
                            if info.owner == "java/lang/Object"
                                && (!is_interface || capture_receiver)
                            {
                                "java/lang/Object".into()
                            } else if !owner_is_applicable
                                && matches!(
                                    self.program.class_by_internal(&info.owner),
                                    Some(owner_class)
                                        if owner_class.flags & crate::model::ACC_INTERFACE != 0
                                )
                            {
                                info.owner.clone()
                            } else {
                                class
                            }
                        }
                        _ => info.owner.clone(),
                    }
                }
            }
            Expr::This(_) => self.class.internal_name.clone(),
            Expr::Super(_) => self.class.super_name.clone(),
            _ => info.owner.clone(),
        }
    }

    fn class_generic_info(&self, name: &str) -> Option<ClassGeneric> {
        if let Some(class) = self.program.class_by_internal(name) {
            return class.signature.as_deref().map(parse_class_signature);
        }
        crate::jdk_generic::class_signature(name).map(parse_class_signature)
    }

    fn method_generic_info(
        &self,
        owner: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<MethodGeneric> {
        if let Some(class) = self.program.class_by_internal(owner) {
            return class
                .methods
                .iter()
                .find(|method| method.name == name && method.descriptor == descriptor)
                .and_then(|method| method.signature.as_deref())
                .map(parse_method_signature);
        }
        crate::jdk_generic::method_signature(owner, name, descriptor).map(parse_method_signature)
    }

    fn self_gtype(&self) -> GType {
        let args = self
            .class_generic_info(&self.class.internal_name)
            .map(|info| {
                info.type_params
                    .iter()
                    .map(|(name, _)| GType::TypeVar(name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        GType::object_with_args(&self.class.internal_name, args)
    }

    fn super_gtype(&self) -> GType {
        if let Some(info) = self.class_generic_info(&self.class.internal_name) {
            let map: BTreeMap<String, GType> = info
                .type_params
                .iter()
                .map(|(name, _)| (name.clone(), GType::TypeVar(name.clone())))
                .collect();
            return info.super_ty.substitute(&map);
        }
        GType::object(&self.class.super_name)
    }

    fn gtype_as_super_args(&self, gty: &GType, target: &str) -> Option<Vec<GType>> {
        match gty {
            GType::Intersection(bounds) => {
                for bound in bounds {
                    if let Some(args) = self.gtype_as_super_args(bound, target) {
                        return Some(args);
                    }
                }
                return None;
            }
            GType::Wildcard { upper, .. } => {
                return self.gtype_as_super_args(upper, target);
            }
            GType::TypeVar(name) => {
                if let Some(bound) = self.type_bounds.get(name) {
                    return self.gtype_as_super_args(bound, target);
                }
                return None;
            }
            _ => {}
        }
        let GType::Object { name, args } = gty else {
            return None;
        };
        if name == target {
            return Some(args.clone());
        }
        let info = self.class_generic_info(name)?;
        let map: BTreeMap<String, GType> = info
            .type_params
            .iter()
            .map(|(param, _)| param.clone())
            .zip(args.iter().cloned())
            .collect();
        let mut supers = Vec::new();
        supers.push(info.super_ty.clone());
        supers.extend(info.interfaces.iter().cloned());
        for sup in supers {
            let substituted = sup.substitute(&map);
            if let GType::Object {
                name: sup_name,
                args: sup_args,
            } = &substituted
            {
                if sup_name == target {
                    return Some(sup_args.clone());
                }
                if let Some(found) = self.gtype_as_super_args(&substituted, target) {
                    return Some(found);
                }
            }
        }
        None
    }

    fn gtype_candidates(&self, gty: &GType) -> Vec<JType> {
        match gty {
            GType::Intersection(bounds) => {
                let mut out = Vec::new();
                for bound in bounds {
                    for candidate in self.gtype_candidates(bound) {
                        if !out.contains(&candidate) {
                            out.push(candidate);
                        }
                    }
                }
                out
            }
            GType::Wildcard { upper, .. } => self.gtype_candidates(upper),
            GType::TypeVar(name) => {
                if let Some(bound) = self.type_bounds.get(name) {
                    self.gtype_candidates(bound)
                } else {
                    alloc::vec![JType::Object("java/lang/Object".into())]
                }
            }
            GType::Object { name, .. } => alloc::vec![JType::Object(name.clone())],
            GType::Array(_) => alloc::vec![gty.erase(&self.type_bounds)],
            GType::Primitive(ty) => alloc::vec![ty.clone()],
            _ => Vec::new(),
        }
    }

    fn unwrap_bound_gtype(&self, gty: &GType) -> GType {
        match gty {
            GType::Wildcard { upper, .. } => self.unwrap_bound_gtype(upper),
            other => other.clone(),
        }
    }

    fn intersect_gtypes(&self, left: &GType, right: &GType) -> GType {
        let left_bound = self.unwrap_bound_gtype(left);
        let right_bound = self.unwrap_bound_gtype(right);
        let left_ty = left_bound.erase(&self.type_bounds);
        let right_ty = right_bound.erase(&self.type_bounds);
        if left_ty == right_ty {
            return left_bound;
        }
        if self.program.is_assignable(&left_ty, &right_ty) {
            return left_bound;
        }
        if self.program.is_assignable(&right_ty, &left_ty) {
            return right_bound;
        }
        let mut bounds = Vec::new();
        let mut add = |bound: GType| {
            let erased = bound.erase(&self.type_bounds);
            if !bounds
                .iter()
                .any(|existing: &GType| existing.erase(&self.type_bounds) == erased)
            {
                bounds.push(bound);
            }
        };
        match left_bound {
            GType::Intersection(items) => {
                for item in items {
                    add(item);
                }
            }
            other => add(other),
        }
        match right_bound {
            GType::Intersection(items) => {
                for item in items {
                    add(item);
                }
            }
            other => add(other),
        }
        GType::Intersection(bounds)
    }

    fn capture_type_argument(&self, actual: &GType, formal_bound: &GType) -> GType {
        match actual {
            GType::Wildcard { upper, lower } => {
                let unbounded = matches!(
                    upper.as_ref(),
                    GType::Object { name, args }
                        if name == "java/lang/Object" && args.is_empty()
                );
                let formal = self.unwrap_bound_gtype(formal_bound);
                let new_upper = if unbounded {
                    formal
                } else {
                    self.intersect_gtypes(&formal, upper)
                };
                GType::Wildcard {
                    upper: Box::new(new_upper),
                    lower: lower.clone(),
                }
            }
            other => other.clone(),
        }
    }

    fn bind_class_type_args(
        &self,
        owner_info: &ClassGeneric,
        actual_args: &[GType],
    ) -> BTreeMap<String, GType> {
        let mut bindings: BTreeMap<String, GType> = BTreeMap::new();
        for (index, (name, formal_bound)) in owner_info.type_params.iter().enumerate() {
            let formal = formal_bound.substitute(&bindings);
            let binding = match actual_args.get(index) {
                Some(actual) => self.capture_type_argument(actual, &formal),
                None => GType::TypeVar(name.clone()),
            };
            bindings.insert(name.clone(), binding);
        }
        bindings
    }

    fn class_bounds_map(&self, name: &str) -> BTreeMap<String, GType> {
        self.class_generic_info(name)
            .map(|info| info.bounds)
            .unwrap_or_default()
    }

    fn field_gtype_from(
        &self,
        owner: &str,
        name: &str,
        fallback: &JType,
        receiver_gtype: Option<&GType>,
    ) -> GType {
        let raw = if let Some(class) = self.program.class_by_internal(owner) {
            class
                .fields
                .iter()
                .find(|field| field.name == name)
                .and_then(|field| field.signature.as_deref())
                .map(parse_field_signature)
        } else {
            None
        };
        let raw = raw.or_else(|| {
            crate::jdk_generic::field_signature(owner, name, &fallback.descriptor())
                .map(parse_field_signature)
        });
        let raw = raw.unwrap_or_else(|| GType::from_jtype(fallback));
        if let Some(receiver) = receiver_gtype {
            if let Some(owner_args) = self.gtype_as_super_args(receiver, owner) {
                let map = self
                    .class_generic_info(owner)
                    .map(|info| self.bind_class_type_args(&info, &owner_args))
                    .unwrap_or_default();
                return raw.substitute(&map);
            }
        }
        raw
    }

    fn semantic_field_type(&self, receiver: Option<&Expr>, field: &FieldInfo) -> JType {
        let receiver_gtype = if let Some(receiver) = receiver {
            if let Some(class) = self.receiver_class_name(receiver) {
                GType::object(&class)
            } else {
                self.expr_gtype(receiver)
            }
        } else {
            self.self_gtype()
        };
        self.field_gtype_from(&field.owner, &field.name, &field.ty, Some(&receiver_gtype))
            .erase(&self.type_bounds)
    }

    fn emit_expr_typed(&mut self, expr: &Expr) -> JType {
        let actual = self.emit_expr(expr);
        let semantic = self.expr_type(expr);
        if actual != semantic {
            self.convert_stack_line(&actual, &semantic, Some(expr.line()));
        }
        semantic
    }

    fn emit_field_read_semantic(
        &mut self,
        is_static: bool,
        index: u16,
        field: &FieldInfo,
        semantic: &JType,
    ) {
        self.emit_u2(if is_static { 0xb2 } else { 0xb4 }, index);
        self.push_stack(VType::from_jtype(&field.ty));
        if semantic != &field.ty {
            self.convert_stack_line(&field.ty, semantic, None);
        }
    }

    fn call_receiver_gtype(&self, callee: &Expr, info: &MethodInfo) -> Option<GType> {
        match callee {
            Expr::This(_) => Some(self.self_gtype()),
            Expr::Super(_) => Some(self.super_gtype()),
            Expr::QualifiedThis(name, _) => {
                let internal = self.class_internal_for_name(name)?;
                if internal == self.class.internal_name {
                    Some(self.self_gtype())
                } else {
                    Some(GType::object(&internal))
                }
            }
            Expr::QualifiedSuper(name, _) => {
                let internal = self.class_internal_for_name(name)?;
                Some(GType::object(&internal))
            }
            Expr::Name(..) => {
                if info.flags & ACC_STATIC != 0 {
                    Some(GType::object(&info.owner))
                } else {
                    Some(self.self_gtype())
                }
            }
            Expr::Field { receiver, .. } => {
                if let Some(class) = self.receiver_class_name(receiver) {
                    Some(GType::object(&class))
                } else {
                    Some(self.expr_gtype(receiver))
                }
            }
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn unify_gtype(
        &self,
        pattern: &GType,
        actual: &GType,
        method_params: &[String],
        bindings: &mut BTreeMap<String, GType>,
        bounds: &BTreeMap<String, GType>,
        target_mode: bool,
        glb_mode: bool,
    ) {
        match pattern {
            GType::TypeVar(name) if method_params.iter().any(|param| param == name) => {
                if target_mode && bindings.contains_key(name) {
                    return;
                }
                let value = box_gtype(actual);
                if let Some(existing) = bindings.get(name).cloned() {
                    if matches!(existing, GType::TypeVar(_)) && !matches!(value, GType::TypeVar(_))
                    {
                        bindings.insert(name.clone(), value);
                        return;
                    }
                    if matches!(value, GType::TypeVar(_)) {
                        return;
                    }
                    let left = existing.erase(bounds);
                    let right = value.erase(bounds);
                    let chosen = if glb_mode {
                        if self.program.is_assignable(&left, &right) {
                            left
                        } else if self.program.is_assignable(&right, &left) {
                            right
                        } else {
                            left
                        }
                    } else {
                        let candidates = self.common_supertype_candidates(&[left, right]);
                        if candidates.len() == 1 {
                            candidates[0].clone()
                        } else {
                            let types: Vec<GType> =
                                candidates.iter().map(GType::from_jtype).collect();
                            bindings.insert(name.clone(), GType::Intersection(types));
                            return;
                        }
                    };
                    bindings.insert(name.clone(), GType::from_jtype(&chosen));
                } else {
                    bindings.insert(name.clone(), value);
                }
            }
            GType::Intersection(patterns) => {
                for pattern in patterns {
                    self.unify_gtype(
                        pattern,
                        actual,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
            }
            GType::Wildcard { upper, lower } => match actual {
                GType::Wildcard {
                    upper: actual_upper,
                    lower: actual_lower,
                } => {
                    self.unify_gtype(
                        upper,
                        actual_upper,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                    if let (Some(lower), Some(actual_lower)) = (lower, actual_lower) {
                        self.unify_gtype(
                            lower,
                            actual_lower,
                            method_params,
                            bindings,
                            bounds,
                            target_mode,
                            true,
                        );
                    }
                }
                _ => {
                    self.unify_gtype(
                        upper,
                        actual,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
            },
            GType::Object { name, args } => match actual {
                GType::Object {
                    name: actual_name,
                    args: actual_args,
                } => {
                    if name == actual_name && args.len() == actual_args.len() {
                        for (left, right) in args.iter().zip(actual_args) {
                            self.unify_gtype(
                                left,
                                right,
                                method_params,
                                bindings,
                                bounds,
                                target_mode,
                                glb_mode,
                            );
                        }
                    } else if !args.is_empty()
                        && name != actual_name
                        && self.program.is_assignable(
                            &JType::Object(actual_name.clone()),
                            &JType::Object(name.clone()),
                        )
                    {
                        if let Some(super_args) = self.gtype_as_super_args(actual, name) {
                            if super_args.len() == args.len() {
                                for (left, right) in args.iter().zip(&super_args) {
                                    self.unify_gtype(
                                        left,
                                        right,
                                        method_params,
                                        bindings,
                                        bounds,
                                        target_mode,
                                        glb_mode,
                                    );
                                }
                            }
                        }
                    }
                }
                GType::Wildcard { upper, .. } => {
                    self.unify_gtype(
                        pattern,
                        upper,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
                GType::Intersection(actual_bounds) => {
                    for bound in actual_bounds {
                        self.unify_gtype(
                            pattern,
                            bound,
                            method_params,
                            bindings,
                            bounds,
                            target_mode,
                            glb_mode,
                        );
                    }
                }
                _ => {}
            },
            GType::Array(element) => {
                if let GType::Array(actual_element) = actual {
                    self.unify_gtype(
                        element,
                        actual_element,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
            }
            _ => {}
        }
    }

    fn compute_call_generic_cached(
        &self,
        callee: &Expr,
        args: &[Expr],
        info: &MethodInfo,
        expected: Option<&GType>,
    ) -> CallGenericInfo {
        if expected.is_none() {
            let key = (
                callee as *const Expr as usize,
                args.as_ptr() as usize,
                args.len(),
            );
            if let Some(cached) = self.call_generic_cache.borrow().get(&key) {
                return cached.clone();
            }
            let computed = self.compute_call_generic(callee, args, info, None);
            self.call_generic_cache
                .borrow_mut()
                .insert(key, computed.clone());
            return computed;
        }
        self.compute_call_generic(callee, args, info, expected)
    }

    fn compute_call_generic(
        &self,
        callee: &Expr,
        args: &[Expr],
        info: &MethodInfo,
        expected: Option<&GType>,
    ) -> CallGenericInfo {
        let mut bounds = self.type_bounds.clone();
        let owner_bounds = self.class_bounds_map(&info.owner);
        for (name, bound) in &owner_bounds {
            bounds.insert(name.clone(), bound.clone());
        }
        let receiver_gtype = self.call_receiver_gtype(callee, info);
        let owner_bindings: BTreeMap<String, GType> = match (
            receiver_gtype.as_ref(),
            self.class_generic_info(&info.owner),
        ) {
            (Some(receiver), Some(owner_info)) => {
                let actual = self
                    .gtype_as_super_args(receiver, &info.owner)
                    .unwrap_or_default();
                self.bind_class_type_args(&owner_info, &actual)
            }
            _ => BTreeMap::new(),
        };
        let method_generic = self.method_generic_info(&info.owner, &info.name, &info.descriptor);
        let Some(method_generic) = method_generic else {
            return CallGenericInfo {
                return_gtype: GType::from_jtype(&info.return_ty),
                param_gtypes: info.params.iter().map(GType::from_jtype).collect(),
                bounds,
                return_erased: info.return_ty.clone(),
            };
        };
        for (name, bound) in &method_generic.bounds {
            bounds.insert(name.clone(), bound.substitute(&owner_bindings));
        }
        let params_pattern: Vec<GType> = method_generic
            .params
            .iter()
            .map(|param| param.substitute(&owner_bindings))
            .collect();
        let ret_pattern = method_generic.ret.substitute(&owner_bindings);
        let method_params: Vec<String> = method_generic
            .type_params
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        let mut bindings: BTreeMap<String, GType> = BTreeMap::new();
        let arg_gtypes: Vec<GType> = args.iter().map(|arg| self.expr_gtype(arg)).collect();
        let pack_varargs = self.should_pack_varargs(Some(info), args, &info.params);
        let is_varargs = info.flags & crate::model::ACC_VARARGS != 0
            && matches!(params_pattern.last(), Some(GType::Array(_)));
        if is_varargs && pack_varargs {
            let fixed = params_pattern.len().saturating_sub(1);
            for index in 0..fixed.min(arg_gtypes.len()) {
                self.unify_gtype(
                    &params_pattern[index],
                    &arg_gtypes[index],
                    &method_params,
                    &mut bindings,
                    &bounds,
                    false,
                    false,
                );
            }
            if let Some(GType::Array(element_pattern)) = params_pattern.last() {
                for actual in arg_gtypes.iter().skip(fixed) {
                    self.unify_gtype(
                        element_pattern,
                        actual,
                        &method_params,
                        &mut bindings,
                        &bounds,
                        false,
                        false,
                    );
                }
            }
        } else {
            for index in 0..params_pattern.len().min(arg_gtypes.len()) {
                self.unify_gtype(
                    &params_pattern[index],
                    &arg_gtypes[index],
                    &method_params,
                    &mut bindings,
                    &bounds,
                    false,
                    false,
                );
            }
        }
        if let Some(expected) = expected {
            self.unify_gtype(
                &ret_pattern,
                expected,
                &method_params,
                &mut bindings,
                &bounds,
                true,
                false,
            );
        }
        for (name, _) in &method_generic.type_params {
            if !bindings.contains_key(name) {
                bindings.insert(name.clone(), GType::TypeVar(name.clone()));
            }
        }
        let mut combined = owner_bindings;
        combined.extend(bindings);
        let return_gtype = method_generic.ret.substitute(&combined);
        let param_gtypes: Vec<GType> = method_generic
            .params
            .iter()
            .map(|param| param.substitute(&combined))
            .collect();
        let param_gtypes = if param_gtypes.len() == info.params.len() {
            param_gtypes
        } else {
            info.params.iter().map(GType::from_jtype).collect()
        };
        let return_erased = return_gtype.erase(&bounds);
        CallGenericInfo {
            return_gtype,
            param_gtypes,
            bounds,
            return_erased,
        }
    }

    fn expr_gtype(&self, expr: &Expr) -> GType {
        match expr {
            Expr::This(_) => self.self_gtype(),
            Expr::Super(_) => self.super_gtype(),
            Expr::QualifiedThis(name, _) => {
                let internal = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone());
                if internal == self.class.internal_name {
                    self.self_gtype()
                } else {
                    GType::object(&internal)
                }
            }
            Expr::QualifiedSuper(name, _) => GType::object(
                &self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.super_name.clone()),
            ),
            Expr::Name(name, _) => {
                if let Some(gty) = self.active_local_gtype(name) {
                    return gty;
                }
                if let Some((ty, _)) = self.class.local_constants.get(name) {
                    return GType::from_jtype(ty);
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    let receiver = self.self_gtype();
                    return self.field_gtype_from(&field.owner, name, &field.ty, Some(&receiver));
                }
                if let Some(class) = self.class_internal_for_name(name) {
                    return GType::object(&class);
                }
                GType::object("java/lang/Object")
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    return GType::Primitive(JType::Int);
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let receiver_gtype = if let Some(class) = self.receiver_class_name(receiver) {
                        GType::object(&class)
                    } else {
                        self.expr_gtype(receiver)
                    };
                    return self.field_gtype_from(
                        &field.owner,
                        name,
                        &field.ty,
                        Some(&receiver_gtype),
                    );
                }
                GType::from_jtype(&self.expr_type(expr))
            }
            Expr::Call { callee, args, .. } => {
                if args.is_empty()
                    && let Expr::Field { receiver, name, .. } = callee.as_ref()
                    && name == "getClass"
                {
                    let receiver_ty = self.expr_gtype(receiver).erase(&self.type_bounds);
                    let upper = if receiver_ty == JType::Null || receiver_ty == JType::Void {
                        GType::object("java/lang/Object")
                    } else {
                        GType::from_jtype(&receiver_ty)
                    };
                    return GType::object_with_args(
                        "java/lang/Class",
                        alloc::vec![GType::wildcard_extends(upper)],
                    );
                }
                if let Some((info, _)) = self.resolve_call(callee, args) {
                    self.compute_call_generic_cached(callee, args, &info, None)
                        .return_gtype
                } else {
                    GType::object("java/lang/Object")
                }
            }
            Expr::New {
                type_sig,
                type_name,
                ..
            } => {
                if let Some(sig) = type_sig {
                    let parsed = parse_type_signature(sig);
                    if parsed.is_reference() {
                        parsed
                    } else {
                        GType::object(type_name)
                    }
                } else {
                    GType::object(type_name)
                }
            }
            Expr::Cast { ty, .. } => GType::from_jtype(ty),
            Expr::ArrayAccess { array, .. } => match self.expr_gtype(array) {
                GType::Array(element) => *element,
                _ => GType::object("java/lang/Object"),
            },
            Expr::NewArray { element, .. } => GType::Array(Box::new(GType::from_jtype(element))),
            Expr::ArrayInit { .. } => GType::Array(Box::new(GType::object("java/lang/Object"))),
            Expr::StringLit(..) => GType::object("java/lang/String"),
            Expr::NullLit(_) => GType::Null,
            Expr::BoolLit(..) => GType::Primitive(JType::Boolean),
            Expr::IntLit(..) => GType::Primitive(JType::Int),
            Expr::LongLit(..) => GType::Primitive(JType::Long),
            Expr::FloatLit(..) => GType::Primitive(JType::Float),
            Expr::DoubleLit(..) => GType::Primitive(JType::Double),
            Expr::CharLit(..) => GType::Primitive(JType::Char),
            Expr::Instanceof { .. } => GType::Primitive(JType::Boolean),
            Expr::ClassLit { ty, .. } => {
                let arg = if ty.is_reference() {
                    GType::from_jtype(ty)
                } else {
                    GType::from_jtype(&box_if_primitive(ty))
                };
                GType::object_with_args("java/lang/Class", alloc::vec![arg])
            }
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => {
                let left = self.expr_gtype(then_expr);
                let right = self.expr_gtype(else_expr);
                if left == right {
                    left
                } else {
                    let left_erased = left.erase(&self.type_bounds);
                    let right_erased = right.erase(&self.type_bounds);
                    let candidates = self.common_supertype_candidates(&[left_erased, right_erased]);
                    if candidates.len() == 1 {
                        GType::from_jtype(&candidates[0])
                    } else {
                        GType::Intersection(candidates.iter().map(GType::from_jtype).collect())
                    }
                }
            }
            _ => GType::from_jtype(&self.expr_type(expr)),
        }
    }

    fn expr_type(&self, expr: &Expr) -> JType {
        match expr {
            Expr::IntLit(..) => JType::Int,
            Expr::LongLit(..) => JType::Long,
            Expr::FloatLit(..) => JType::Float,
            Expr::DoubleLit(..) => JType::Double,
            Expr::CharLit(..) => JType::Char,
            Expr::BoolLit(..) => JType::Boolean,
            Expr::StringLit(..) => JType::Object("java/lang/String".into()),
            Expr::NullLit(_) => JType::Null,
            Expr::This(_) => JType::Object(self.class.internal_name.clone()),
            Expr::Super(_) => JType::Object(self.class.super_name.clone()),
            Expr::QualifiedThis(name, _) => JType::Object(
                self.class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone()),
            ),
            Expr::QualifiedSuper(name, _) => JType::Object(
                self.class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.super_name.clone()),
            ),
            Expr::SuperQualifier(..) => JType::Object(self.class.super_name.clone()),
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some((ty, _)) = self.class.local_constants.get(name) {
                    return ty.clone();
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return self.semantic_field_type(None, &field);
                }
                if let Some(class) = self.class_internal_for_name(name) {
                    return JType::Object(class);
                }
                JType::Object("java/lang/Object".into())
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    return JType::Int;
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return self.semantic_field_type(Some(receiver), &field);
                }
                JType::Object("java/lang/Object".into())
            }
            Expr::New { type_name, .. } => JType::Object(type_name.clone()),
            Expr::ClassLit { .. } => JType::Object("java/lang/Class".into()),
            Expr::NewArray {
                element,
                dims,
                init,
                ..
            } => {
                let count = if dims.is_empty() {
                    usize::from(init.is_some())
                } else {
                    dims.len()
                };
                let mut ty = element.clone();
                for _ in 0..count {
                    ty = JType::Array(Box::new(ty));
                }
                ty
            }
            Expr::ArrayAccess { array, .. } => match self.expr_type(array) {
                JType::Array(element) => *element,
                _ => JType::Object("java/lang/Object".into()),
            },
            Expr::ArrayInit { .. } => {
                JType::Array(Box::new(JType::Object("java/lang/Object".into())))
            }
            Expr::Instanceof { .. } => JType::Boolean,
            Expr::Unary { op, expr, .. } => {
                let inner = self.expr_type(expr);
                match op {
                    UnaryOp::Not => JType::Boolean,
                    UnaryOp::Plus | UnaryOp::Minus | UnaryOp::BitNot => {
                        if inner.is_int_like() {
                            JType::Int
                        } else {
                            inner
                        }
                    }
                    UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                        inner
                    }
                }
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.expr_type(lhs);
                let right = self.expr_type(rhs);
                let left_num = if left.is_reference() {
                    unboxed_type(&left).unwrap_or_else(|| left.clone())
                } else {
                    left.clone()
                };
                let right_num = if right.is_reference() {
                    unboxed_type(&right).unwrap_or_else(|| right.clone())
                } else {
                    right.clone()
                };
                match op {
                    BinOp::Eq
                    | BinOp::Ne
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
                    | BinOp::AndAnd
                    | BinOp::OrOr => JType::Boolean,
                    BinOp::Add => {
                        if is_string(&left) || is_string(&right) {
                            JType::Object("java/lang/String".into())
                        } else {
                            numeric_promote(&left_num, &right_num)
                        }
                    }
                    BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        numeric_promote(&left_num, &right_num)
                    }
                    BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
                        if left_num == JType::Long {
                            JType::Long
                        } else {
                            JType::Int
                        }
                    }
                    BinOp::And | BinOp::Or | BinOp::Xor => {
                        if left == JType::Boolean && right == JType::Boolean {
                            JType::Boolean
                        } else {
                            numeric_promote(&left_num, &right_num)
                        }
                    }
                }
            }
            Expr::Assign { lhs, .. } => self.lvalue_type(lhs),
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => self.ternary_type(then_expr, else_expr),
            Expr::Cast { ty, .. } => ty.clone(),
            Expr::Call { callee, args, .. } => {
                if let Expr::Super(_) | Expr::This(_) = callee.as_ref() {
                    return JType::Void;
                }
                if let Some((info, _)) = self.resolve_call(callee, args) {
                    self.compute_call_generic_cached(callee, args, &info, None)
                        .return_erased
                } else {
                    JType::Object("java/lang/Object".into())
                }
            }
        }
    }

    fn ternary_type(&self, then_expr: &Expr, else_expr: &Expr) -> JType {
        let then_ty = self.expr_type(then_expr);
        let else_ty = self.expr_type(else_expr);
        if then_ty == else_ty {
            return then_ty;
        }
        let then_unboxed = unboxed_type(&then_ty);
        let else_unboxed = unboxed_type(&else_ty);
        if let (Some(then_prim), Some(else_prim)) = (&then_unboxed, &else_unboxed) {
            if is_numeric_type(then_prim) && is_numeric_type(else_prim) {
                if let Some(small) =
                    subrange_conditional_type(then_prim, else_prim, then_expr, else_expr, self)
                {
                    return small;
                }
                return numeric_promote(then_prim, else_prim);
            }
            if *then_prim == JType::Boolean && *else_prim == JType::Boolean {
                return JType::Boolean;
            }
        }
        let then_boxed = box_if_primitive(&then_ty);
        let else_boxed = box_if_primitive(&else_ty);
        if then_boxed == JType::Null {
            return else_boxed;
        }
        if else_boxed == JType::Null {
            return then_boxed;
        }
        if then_boxed == else_boxed {
            return then_boxed;
        }
        if matches!(&then_boxed, JType::Object(_) | JType::Array(_))
            && matches!(&else_boxed, JType::Object(_) | JType::Array(_))
        {
            return self.common_supertype_of(&[then_boxed, else_boxed]);
        }
        JType::Object("java/lang/Object".into())
    }

    fn lvalue_type(&self, lhs: &Expr) -> JType {
        match lhs {
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return field.ty;
                }
                JType::Int
            }
            Expr::Field { receiver, name, .. } => self
                .resolve_field_expr(receiver, name)
                .map_or(JType::Int, |field| field.ty),
            _ => self.expr_type(lhs),
        }
    }

    fn resolve_call(&self, callee: &Expr, args: &[Expr]) -> Option<(MethodInfo, CallKind)> {
        let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
        match callee {
            Expr::Name(name, _) => {
                if let Some(mut info) =
                    self.program
                        .resolve_method(&self.class.internal_name, name, &arg_types)
                {
                    info.owner = self.class.internal_name.clone();
                    let kind = if info.flags & ACC_STATIC != 0 {
                        CallKind::Static
                    } else {
                        CallKind::Virtual
                    };
                    return Some((info, kind));
                }
                let mut outer = self.class.outer.clone();
                let mut outer_guard = 0;
                while let Some(outer_name) = outer {
                    outer_guard += 1;
                    if outer_guard > 32 {
                        break;
                    }
                    if let Some(mut info) = self.program.resolve_method_for(
                        &outer_name,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        info.owner = outer_name.clone();
                        let kind = if info.flags & ACC_STATIC != 0 {
                            CallKind::Static
                        } else {
                            CallKind::Virtual
                        };
                        return Some((info, kind));
                    }
                    outer = self
                        .program
                        .class_by_internal(&outer_name)
                        .and_then(|class| class.outer.clone());
                }
                let mut owners = Vec::new();
                if let Some(owner) = self.class.static_imports.get(name) {
                    owners.push(owner.clone());
                }
                owners.extend(self.class.static_wildcard_imports.iter().rev().cloned());
                for owner in owners {
                    if let Some(mut info) = self.program.resolve_method_for(
                        &owner,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        info.flags |= ACC_STATIC;
                        info.owner = owner.clone();
                        return Some((info, CallKind::Static));
                    }
                    if let Some(mut info) =
                        external_method_info(self.program, &owner, name, &arg_types, true)
                    {
                        info.owner = owner.clone();
                        return Some((info, CallKind::Static));
                    }
                }
                if let Some(mut info) = external_method_info(
                    self.program,
                    &self.class.internal_name,
                    name,
                    &arg_types,
                    false,
                ) {
                    if info.owner != "java/lang/Object" {
                        info.owner = self.class.internal_name.clone();
                    }
                    let kind = if info.flags & ACC_STATIC != 0 {
                        CallKind::Static
                    } else {
                        CallKind::Virtual
                    };
                    return Some((info, kind));
                }
                None
            }
            Expr::Field { receiver, name, .. } => {
                if let Expr::QualifiedSuper(target_name, _) = receiver.as_ref() {
                    let class = self
                        .qualified_super_parts(target_name)
                        .map(|(_, lookup)| lookup)
                        .unwrap_or_else(|| self.class.super_name.clone());
                    if let Some(info) = self.program.resolve_method_for(
                        &class,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        return Some((info, CallKind::Special));
                    }
                    if let Some(info) =
                        external_method_info(self.program, &class, name, &arg_types, false)
                    {
                        return Some((info, CallKind::Special));
                    }
                    return None;
                }
                if let Some(class) = self.receiver_class_name(receiver) {
                    if class == "java/lang/Math" {
                        return builtin_math(name, &arg_types).map(|info| (info, CallKind::Static));
                    }
                    if let Some(info) = self.program.resolve_method_for(
                        &class,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        let kind = if info.flags & ACC_STATIC != 0 {
                            CallKind::Static
                        } else {
                            CallKind::Virtual
                        };
                        return Some((info, kind));
                    }
                    if let Some(info) =
                        external_method_info(self.program, &class, name, &arg_types, true)
                    {
                        return Some((info, CallKind::Static));
                    }
                    return None;
                }
                if matches!(receiver.as_ref(), Expr::Super(_)) {
                    if let Some(info) = self.program.resolve_method_for(
                        &self.class.super_name,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        return Some((info, CallKind::Special));
                    }
                    if let Some(info) = external_method_info(
                        self.program,
                        &self.class.super_name,
                        name,
                        &arg_types,
                        false,
                    ) {
                        return Some((info, CallKind::Special));
                    }
                    return None;
                }
                let receiver_ty = self.expr_type(receiver);
                match receiver_ty.clone() {
                    JType::Array(_) => {
                        if name == "clone" && arg_types.is_empty() {
                            let descriptor = receiver_ty.descriptor();
                            return Some((
                                MethodInfo {
                                    owner: descriptor,
                                    name: "clone".into(),
                                    descriptor: "()Ljava/lang/Object;".into(),
                                    flags: 0,
                                    return_ty: receiver_ty.clone(),
                                    params: Vec::new(),
                                    varargs_generic: false,
                                    is_constructor: false,
                                },
                                CallKind::Virtual,
                            ));
                        }
                        builtin_any_object_method(name, &arg_types)
                            .map(|info| (info, CallKind::Virtual))
                    }
                    JType::Object(class) => {
                        if class == "java/lang/String" || class == "String" {
                            if let Some(info) = builtin_string_method(name, &arg_types) {
                                return Some((info, CallKind::Virtual));
                            }
                        }
                        if class == "java/io/PrintStream" {
                            if let Some(info) = builtin_print_stream(name, &arg_types) {
                                return Some((info, CallKind::Virtual));
                            }
                        }
                        if class == "java/lang/Object" {
                            if name == "toString" && arg_types.is_empty() {
                                return Some((
                                    builtin_object_method("toString", "()Ljava/lang/String;"),
                                    CallKind::Virtual,
                                ));
                            }
                            if name == "equals" && arg_types.len() == 1 {
                                return Some((
                                    builtin_object_method("equals", "(Ljava/lang/Object;)Z"),
                                    CallKind::Virtual,
                                ));
                            }
                        }
                        if let Some(info) = self.program.resolve_method_for(
                            &class,
                            name,
                            &arg_types,
                            Some(&self.class.internal_name),
                        ) {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        if let Some(info) =
                            external_method_info(self.program, &class, name, &arg_types, false)
                        {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        let receiver_gtype = self.expr_gtype(receiver);
                        for candidate in self.gtype_candidates(&receiver_gtype) {
                            let JType::Object(candidate_name) = candidate else {
                                continue;
                            };
                            if candidate_name == class {
                                continue;
                            }
                            if let Some(info) = self.program.resolve_method_for(
                                &candidate_name,
                                name,
                                &arg_types,
                                Some(&self.class.internal_name),
                            ) {
                                let kind = if info.flags & ACC_STATIC != 0 {
                                    CallKind::Static
                                } else {
                                    CallKind::Virtual
                                };
                                return Some((info, kind));
                            }
                            if let Some(info) = external_method_info(
                                self.program,
                                &candidate_name,
                                name,
                                &arg_types,
                                false,
                            ) {
                                let kind = if info.flags & ACC_STATIC != 0 {
                                    CallKind::Static
                                } else {
                                    CallKind::Virtual
                                };
                                return Some((info, kind));
                            }
                        }
                        builtin_any_object_method(name, &arg_types)
                            .map(|info| (info, CallKind::Virtual))
                    }
                    _ => None,
                }
            }
            Expr::Super(_) => None,
            _ => None,
        }
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn current_this_vtype(&self) -> VType {
        if self.method.is_constructor
            && self.method.flags & ACC_STATIC == 0
            && !self.this_initialized
        {
            VType::UninitializedThis
        } else {
            VType::Object(self.class.internal_name.clone())
        }
    }

    fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
        let value = self.eval_const(expr)?;
        const_to_i64(&value)
    }

    fn active_local_const(&self, name: &str) -> Option<ConstValue> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .and_then(|(_, local)| local.const_value.clone())
    }

    fn eval_const_string(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::StringLit(value, _) => Some(value.clone()),
            Expr::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
                ..
            } if is_string(&self.expr_type(expr)) => {
                let mut left = self.const_to_concat_string(lhs)?;
                let right = self.const_to_concat_string(rhs)?;
                left.push_str(&right);
                Some(left)
            }
            _ => match self.eval_const(expr) {
                Some(ConstValue::String(value)) => Some(value),
                _ => None,
            },
        }
    }

    fn const_to_concat_string(&self, expr: &Expr) -> Option<String> {
        let ty = self.expr_type(expr);
        if is_string(&ty) {
            return self.eval_const_string(expr);
        }
        let value = self.eval_const(expr)?;
        const_display(&value, &ty)
    }

    fn lowered_const_value(&self, expr: &Expr) -> Option<ConstValue> {
        match expr {
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let condition = self.eval_const(cond)?;
                let truthy = const_to_i32_inner(&condition)? != 0;
                let (branch, branch_ty) = if truthy {
                    (then_expr.as_ref(), self.expr_type(then_expr))
                } else {
                    (else_expr.as_ref(), self.expr_type(else_expr))
                };
                if matches!(branch, Expr::NullLit(_)) {
                    return None;
                }
                let value = self.lowered_const_value(branch)?;
                let target = self.expr_type(expr);
                if is_string(&target) {
                    if let ConstValue::String(text) = value {
                        return Some(ConstValue::String(text));
                    }
                    return const_display(&value, &branch_ty).map(ConstValue::String);
                }
                coerce_const(value, &branch_ty, &target)
            }
            _ => self.eval_const(expr),
        }
    }

    fn const_eval(&self, expr: &Expr) -> Option<ConstValue> {
        self.eval_const(expr)
    }

    fn eval_const(&self, expr: &Expr) -> Option<ConstValue> {
        let ty = self.expr_type(expr);
        match expr {
            Expr::IntLit(value, _) => Some(ConstValue::Integer(*value)),
            Expr::LongLit(value, _) => Some(ConstValue::Long(*value)),
            Expr::FloatLit(bits, _) => Some(ConstValue::Float(*bits)),
            Expr::DoubleLit(bits, _) => Some(ConstValue::Double(*bits)),
            Expr::CharLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
            Expr::BoolLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
            Expr::StringLit(value, _) => Some(ConstValue::String(value.clone())),
            Expr::Name(name, _) => {
                if self.active_local(name).is_some() {
                    return self.active_local_const(name);
                }
                if let Some((_, value)) = self.class.local_constants.get(name) {
                    return Some(value.clone());
                }
                if let Some(field) = self.lookup_field_in_current(name)
                    && field.flags & 0x0010 != 0
                {
                    return field.constant;
                }
                None
            }
            Expr::Field { receiver, name, .. } => {
                self.receiver_class_name(receiver)?;
                let field = self.resolve_field_expr(receiver, name)?;
                if field.flags & 0x0010 == 0 {
                    return None;
                }
                field.constant
            }
            Expr::Unary { op, expr, .. } => {
                let inner_ty = self.expr_type(expr);
                let value = self.eval_const(expr)?;
                match op {
                    UnaryOp::Plus => {
                        if matches!(ty, JType::Boolean | JType::Object(_) | JType::Array(_)) {
                            None
                        } else if ty.is_int_like() {
                            coerce_const(value, &inner_ty, &JType::Int)
                        } else {
                            coerce_const(value, &inner_ty, &ty)
                        }
                    }
                    UnaryOp::Minus => match ty {
                        JType::Long => Some(ConstValue::Long(-const_to_i64(&value)?)),
                        JType::Float => Some(ConstValue::Float((-const_to_f32(&value)?).to_bits())),
                        JType::Double => {
                            Some(ConstValue::Double((-const_to_f64(&value)?).to_bits()))
                        }
                        JType::Byte | JType::Short | JType::Char | JType::Int => {
                            let value = const_to_i32_inner(&value)?;
                            Some(ConstValue::Integer(coerce_integral_i32(
                                value.wrapping_neg(),
                                &ty,
                            )))
                        }
                        _ => None,
                    },
                    UnaryOp::BitNot => match ty {
                        JType::Long => Some(ConstValue::Long(!const_to_i64(&value)?)),
                        JType::Byte | JType::Short | JType::Char | JType::Int => {
                            let value = const_to_i32_inner(&value)?;
                            Some(ConstValue::Integer(coerce_integral_i32(!value, &ty)))
                        }
                        _ => None,
                    },
                    UnaryOp::Not => {
                        if matches!(inner_ty, JType::Boolean) {
                            let value = const_to_i32_inner(&value)?;
                            if value == 0 {
                                Some(ConstValue::Integer(1))
                            } else {
                                Some(ConstValue::Integer(0))
                            }
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let lhs_ty = self.expr_type(lhs);
                let rhs_ty = self.expr_type(rhs);
                if *op == BinOp::Add && is_string(&ty) {
                    return self.eval_const_string(expr).map(ConstValue::String);
                }
                match op {
                    BinOp::AndAnd | BinOp::OrOr => {
                        if lhs_ty != JType::Boolean || rhs_ty != JType::Boolean {
                            return None;
                        }
                        let left = const_to_i32_inner(&self.eval_const(lhs)?)? != 0;
                        let right = const_to_i32_inner(&self.eval_const(rhs)?)? != 0;
                        let result = if *op == BinOp::AndAnd {
                            left && right
                        } else {
                            left || right
                        };
                        Some(ConstValue::Integer(i32::from(result)))
                    }
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        let left_value = self.eval_const(lhs)?;
                        let right_value = self.eval_const(rhs)?;
                        if lhs_ty == JType::Boolean && rhs_ty == JType::Boolean {
                            if !matches!(op, BinOp::Eq | BinOp::Ne) {
                                return None;
                            }
                            let left = const_to_i32_inner(&left_value)? != 0;
                            let right = const_to_i32_inner(&right_value)? != 0;
                            return Some(ConstValue::Integer(i32::from(if *op == BinOp::Eq {
                                left == right
                            } else {
                                left != right
                            })));
                        }
                        if !is_numeric_type(&lhs_ty) || !is_numeric_type(&rhs_ty) {
                            return None;
                        }
                        let promoted = numeric_promote(&lhs_ty, &rhs_ty);
                        let left = coerce_const(left_value, &lhs_ty, &promoted)?;
                        let right = coerce_const(right_value, &rhs_ty, &promoted)?;
                        let result = compare_numeric(&left, &right, *op, &promoted)?;
                        Some(ConstValue::Integer(i32::from(result)))
                    }
                    BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
                        let shift_ty = if ty == JType::Long {
                            JType::Long
                        } else {
                            JType::Int
                        };
                        let left_value = self.eval_const(lhs)?;
                        let right_value = self.eval_const(rhs)?;
                        let left = coerce_const(left_value, &lhs_ty, &shift_ty)?;
                        let shifted_by = const_to_i64(&right_value)? as u32;
                        if shift_ty == JType::Long {
                            let left = const_to_i64(&left)?;
                            let amount = shifted_by & 0x3f;
                            Some(ConstValue::Long(match op {
                                BinOp::Shl => left.wrapping_shl(amount),
                                BinOp::Shr => left.wrapping_shr(amount),
                                BinOp::Ushr => ((left as u64).wrapping_shr(amount)) as i64,
                                _ => return None,
                            }))
                        } else {
                            let left = const_to_i32_inner(&left)?;
                            let amount = shifted_by & 0x1f;
                            Some(ConstValue::Integer(match op {
                                BinOp::Shl => left.wrapping_shl(amount),
                                BinOp::Shr => left.wrapping_shr(amount),
                                BinOp::Ushr => ((left as u32).wrapping_shr(amount)) as i32,
                                _ => return None,
                            }))
                        }
                    }
                    BinOp::And | BinOp::Or | BinOp::Xor
                        if lhs_ty == JType::Boolean && rhs_ty == JType::Boolean =>
                    {
                        let left = const_to_i32_inner(&self.eval_const(lhs)?)? != 0;
                        let right = const_to_i32_inner(&self.eval_const(rhs)?)? != 0;
                        let result = match op {
                            BinOp::And => left & right,
                            BinOp::Or => left | right,
                            BinOp::Xor => left ^ right,
                            _ => false,
                        };
                        Some(ConstValue::Integer(i32::from(result)))
                    }
                    BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Rem
                    | BinOp::And
                    | BinOp::Or
                    | BinOp::Xor => {
                        if !is_numeric_type(&lhs_ty) || !is_numeric_type(&rhs_ty) {
                            return None;
                        }
                        let left_value = self.eval_const(lhs)?;
                        let right_value = self.eval_const(rhs)?;
                        let promoted = numeric_promote(&lhs_ty, &rhs_ty);
                        let left = coerce_const(left_value, &lhs_ty, &promoted)?;
                        let right = coerce_const(right_value, &rhs_ty, &promoted)?;
                        let result = match promoted {
                            JType::Long => {
                                let left = const_to_i64(&left)?;
                                let right = const_to_i64(&right)?;
                                ConstValue::Long(match op {
                                    BinOp::Add => left.wrapping_add(right),
                                    BinOp::Sub => left.wrapping_sub(right),
                                    BinOp::Mul => left.wrapping_mul(right),
                                    BinOp::Div => {
                                        if right == 0 {
                                            return None;
                                        }
                                        if left == i64::MIN && right == -1 {
                                            i64::MIN
                                        } else {
                                            left / right
                                        }
                                    }
                                    BinOp::Rem => {
                                        if right == 0 {
                                            return None;
                                        }
                                        if left == i64::MIN && right == -1 {
                                            0
                                        } else {
                                            left % right
                                        }
                                    }
                                    BinOp::And => left & right,
                                    BinOp::Or => left | right,
                                    BinOp::Xor => left ^ right,
                                    _ => return None,
                                })
                            }
                            JType::Float => {
                                let left = const_to_f32(&left)?;
                                let right = const_to_f32(&right)?;
                                let result = match op {
                                    BinOp::Add => left + right,
                                    BinOp::Sub => left - right,
                                    BinOp::Mul => left * right,
                                    BinOp::Div => left / right,
                                    BinOp::Rem => left % right,
                                    _ => return None,
                                };
                                ConstValue::Float(result.to_bits())
                            }
                            JType::Double => {
                                let left = const_to_f64(&left)?;
                                let right = const_to_f64(&right)?;
                                let result = match op {
                                    BinOp::Add => left + right,
                                    BinOp::Sub => left - right,
                                    BinOp::Mul => left * right,
                                    BinOp::Div => left / right,
                                    BinOp::Rem => left % right,
                                    _ => return None,
                                };
                                ConstValue::Double(result.to_bits())
                            }
                            _ => {
                                let left = const_to_i32_inner(&left)?;
                                let right = const_to_i32_inner(&right)?;
                                ConstValue::Integer(match op {
                                    BinOp::Add => left.wrapping_add(right),
                                    BinOp::Sub => left.wrapping_sub(right),
                                    BinOp::Mul => left.wrapping_mul(right),
                                    BinOp::Div => {
                                        if right == 0 {
                                            return None;
                                        }
                                        if left == i32::MIN && right == -1 {
                                            i32::MIN
                                        } else {
                                            left / right
                                        }
                                    }
                                    BinOp::Rem => {
                                        if right == 0 {
                                            return None;
                                        }
                                        if left == i32::MIN && right == -1 {
                                            0
                                        } else {
                                            left % right
                                        }
                                    }
                                    BinOp::And => left & right,
                                    BinOp::Or => left | right,
                                    BinOp::Xor => left ^ right,
                                    _ => return None,
                                })
                            }
                        };
                        Some(result)
                    }
                }
            }
            Expr::Cast {
                ty: target, expr, ..
            } => {
                let value = self.eval_const(expr)?;
                let source = self.expr_type(expr);
                if source == *target {
                    return Some(value);
                }
                if matches!(target, JType::Boolean) {
                    if source == JType::Boolean {
                        let normalized = i32::from(const_to_i32_inner(&value)? != 0);
                        return Some(ConstValue::Integer(normalized));
                    }
                    return None;
                }
                if matches!(
                    target,
                    JType::Byte
                        | JType::Short
                        | JType::Char
                        | JType::Int
                        | JType::Long
                        | JType::Float
                        | JType::Double
                ) {
                    if !is_numeric_type(&source) && source != JType::Boolean {
                        return None;
                    }
                    if source == JType::Boolean {
                        return None;
                    }
                    return coerce_const(value, &source, target);
                }
                if matches!(target, JType::Object(name) if name == "java/lang/String") {
                    if let ConstValue::String(value) = value {
                        return Some(ConstValue::String(value));
                    }
                }
                None
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let condition = self.eval_const(cond)?;
                let truthy = const_to_i32_inner(&condition)? != 0;
                let then_ty = self.expr_type(then_expr);
                let else_ty = self.expr_type(else_expr);
                let then_value = self.eval_const(then_expr)?;
                let else_value = self.eval_const(else_expr)?;
                let (value, branch_ty) = if truthy {
                    (then_value, then_ty)
                } else {
                    (else_value, else_ty)
                };
                if is_string(&ty) {
                    if let ConstValue::String(text) = value {
                        return Some(ConstValue::String(text));
                    }
                    if let Some(text) = const_display(&value, &branch_ty) {
                        return Some(ConstValue::String(text));
                    }
                    return None;
                }
                coerce_const(value, &branch_ty, &ty)
            }
            _ => None,
        }
    }

    fn emit_const_value(&mut self, value: &ConstValue) {
        match value {
            ConstValue::Integer(value) => self.emit_int(*value),
            ConstValue::Long(value) => self.emit_long(*value),
            ConstValue::Float(bits) => self.emit_float(*bits),
            ConstValue::Double(bits) => self.emit_double(*bits),
            ConstValue::String(value) => {
                let index = self.pool.string(value);
                self.emit_ldc(index);
                self.push_stack(VType::Object("java/lang/String".into()));
            }
        }
    }

    fn emit_constant_class_refs(&mut self, expr: &Expr) {
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                self.emit_constant_class_refs(lhs);
                self.emit_constant_class_refs(rhs);
            }
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.emit_constant_class_refs(expr);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.emit_constant_class_refs(cond);
                self.emit_constant_class_refs(then_expr);
                self.emit_constant_class_refs(else_expr);
            }
            Expr::Name(name, _) => {
                if self.active_local(name).is_some()
                    || self.class.local_constants.contains_key(name)
                {
                    return;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    if !field.owner.is_empty()
                        && (self.program.class_by_internal(&field.owner).is_some()
                            || crate::jdk_lookup::class_info(&field.owner).is_some())
                    {
                        self.pool.class(&field.owner);
                    }
                }
            }
            Expr::Field { receiver, .. } => {
                if let JType::Object(name) = self.expr_type(receiver) {
                    if self.program.class_by_internal(&name).is_some()
                        || crate::jdk_lookup::class_info(&name).is_some()
                    {
                        self.pool.class(&name);
                    }
                }
            }
            _ => {}
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> JType {
        if let Some(value) = self.const_eval(expr) {
            let ty = self.expr_type(expr);
            self.emit_constant_class_refs(expr);
            self.emit_const_value(&value);
            return ty;
        }
        match expr {
            Expr::IntLit(value, _) => {
                self.emit_int(*value);
                JType::Int
            }
            Expr::LongLit(value, _) => {
                self.emit_long(*value);
                JType::Long
            }
            Expr::FloatLit(bits, _) => {
                self.emit_float(*bits);
                JType::Float
            }
            Expr::DoubleLit(bits, _) => {
                self.emit_double(*bits);
                JType::Double
            }
            Expr::CharLit(value, _) => {
                self.emit_int(i32::from(*value));
                JType::Char
            }
            Expr::BoolLit(value, _) => {
                self.emit_op(if *value { 0x04 } else { 0x03 });
                self.push_stack(VType::Int);
                JType::Boolean
            }
            Expr::StringLit(value, _) => {
                let index = self.pool.string(value);
                self.emit_ldc(index);
                self.push_stack(VType::Object("java/lang/String".into()));
                JType::Object("java/lang/String".into())
            }
            Expr::NullLit(_) => {
                self.emit_op(0x01);
                self.push_stack(VType::Null);
                JType::Null
            }
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    self.emit_load(&ty, slot);
                    ty
                } else if let Some((field, chain)) = self.lookup_field_chain(name) {
                    let owner = if chain.is_empty() {
                        self.class.internal_name.clone()
                    } else {
                        field.owner.clone()
                    };
                    let semantic_ty = if chain.is_empty() {
                        self.semantic_field_type(None, &field)
                    } else {
                        self.semantic_field_type(Some(&Expr::This(0)), &field)
                    };
                    if field.flags & ACC_STATIC != 0 {
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        self.emit_u2(0xb2, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    } else {
                        if chain.is_empty() {
                            self.emit_op(0x2a);
                            self.push_stack(self.current_this_vtype());
                        } else {
                            let _ = self.emit_load_this_at_chain(&chain);
                        }
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        self.pop_stack();
                        self.emit_u2(0xb4, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    }
                    if semantic_ty != field.ty && !self.raw_field_access {
                        self.convert_stack_line(&field.ty, &semantic_ty, Some(expr.line()));
                    }
                    if self.raw_field_access {
                        field.ty
                    } else {
                        semantic_ty
                    }
                } else if let Some((field, owner)) = self.lookup_static_import_field(name) {
                    let index = self
                        .pool
                        .fieldref(&owner, &field.name, &field.ty.descriptor());
                    self.emit_u2(0xb2, index);
                    self.push_stack(VType::from_jtype(&field.ty));
                    field.ty
                } else {
                    // Class reference expression; not a value.
                    JType::Object(
                        self.class_internal_for_name(name)
                            .unwrap_or_else(|| "java/lang/Object".into()),
                    )
                }
            }
            Expr::This(_) => {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
                JType::Object(self.class.internal_name.clone())
            }
            Expr::Super(_) => {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
                JType::Object(self.class.super_name.clone())
            }
            Expr::QualifiedThis(name, _) => {
                let target = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone());
                if target == self.class.internal_name || !self.emit_enclosing_instance(&target) {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
                JType::Object(target)
            }
            Expr::QualifiedSuper(name, _) => {
                let target = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.super_name.clone());
                let target_is_interface = self
                    .program
                    .class_by_internal(&target)
                    .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0);
                if target == self.class.internal_name
                    || target_is_interface
                    || !self.emit_enclosing_instance(&target)
                {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
                JType::Object(target)
            }
            Expr::SuperQualifier(qualifier, _) => self.emit_expr(qualifier),
            Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } => {
                if let Expr::QualifiedSuper(target_name, _) = receiver.as_ref()
                    && let Some((_, lookup)) = self.qualified_super_parts(target_name)
                    && let Some(field) = resolve_field_in_hierarchy(self.program, &lookup, name)
                {
                    if let Some(accessor) = self
                        .program
                        .qualified_super_accessors
                        .get(site_id)
                        .and_then(|list| list.first())
                        .cloned()
                    {
                        if accessor.has_receiver {
                            self.emit_expr(receiver);
                            self.pop_stack();
                        } else {
                            self.emit_expr(receiver);
                            self.pop_stack();
                            self.emit_op(0x57);
                        }
                        let methodref = self.pool.methodref(
                            &accessor.acc_owner,
                            &accessor.name,
                            &accessor.descriptor,
                        );
                        self.emit_u2(0xb8, methodref);
                        self.push_stack(VType::from_jtype(&accessor.return_ty));
                        return field.ty;
                    }
                }
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    self.emit_expr_typed(receiver);
                    self.pop_stack();
                    self.emit_op(0xbe);
                    self.push_stack(VType::Int);
                    return JType::Int;
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    if let Some(value) = field.constant.clone() {
                        if field.flags & ACC_STATIC != 0 {
                            if self.receiver_class_name(receiver).is_none() {
                                self.emit_expr_void(receiver);
                            }
                        } else {
                            self.emit_expr(receiver);
                            let require = self.pool.methodref(
                                "java/util/Objects",
                                "requireNonNull",
                                "(Ljava/lang/Object;)Ljava/lang/Object;",
                            );
                            self.pop_stack();
                            self.emit_u2(0xb8, require);
                            self.push_stack(VType::Object("java/lang/Object".into()));
                            self.pop_stack();
                            self.emit_op(0x57);
                        }
                        self.emit_const_value(&value);
                        return field.ty;
                    }
                    let descriptor = field.ty.descriptor();
                    let owner = self.field_site_owner(receiver, &field);
                    let semantic_ty = self.semantic_field_type(Some(receiver), &field);
                    if field.flags & ACC_STATIC != 0 {
                        if self.receiver_class_name(receiver).is_none() {
                            self.emit_expr_void(receiver);
                        }
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.emit_u2(0xb2, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    } else {
                        self.emit_expr_typed(receiver);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.pop_stack();
                        self.emit_u2(0xb4, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    }
                    if semantic_ty != field.ty && !self.raw_field_access {
                        self.convert_stack_line(&field.ty, &semantic_ty, Some(expr.line()));
                    }
                    if self.raw_field_access {
                        field.ty
                    } else {
                        semantic_ty
                    }
                } else {
                    // Unsupported/unknown field access.
                    self.emit_expr(receiver);
                    JType::Object("java/lang/Object".into())
                }
            }
            Expr::Call {
                callee, args, line, ..
            } => self.emit_call(callee, args, *line),
            Expr::ClassLit { ty, .. } => {
                let primitive_owner = match ty {
                    JType::Boolean => Some("java/lang/Boolean"),
                    JType::Byte => Some("java/lang/Byte"),
                    JType::Short => Some("java/lang/Short"),
                    JType::Char => Some("java/lang/Character"),
                    JType::Int => Some("java/lang/Integer"),
                    JType::Long => Some("java/lang/Long"),
                    JType::Float => Some("java/lang/Float"),
                    JType::Double => Some("java/lang/Double"),
                    JType::Void => Some("java/lang/Void"),
                    _ => None,
                };
                if let Some(owner) = primitive_owner {
                    let index = self.pool.fieldref(owner, "TYPE", "Ljava/lang/Class;");
                    self.emit_u2(0xb2, index);
                } else {
                    let name = match ty {
                        JType::Object(name) => name.clone(),
                        other => other.descriptor(),
                    };
                    let index = self.pool.class(&name);
                    self.emit_ldc(index);
                }
                self.push_stack(VType::Object("java/lang/Class".into()));
                JType::Object("java/lang/Class".into())
            }
            Expr::New {
                receiver,
                type_name,
                args,
                ..
            } => {
                let effective_type = if let Some(receiver) = receiver {
                    let receiver_class = match self.expr_type(receiver) {
                        JType::Object(name) => Some(name),
                        _ => None,
                    };
                    if let Some(receiver_class) = receiver_class {
                        let simple = type_name
                            .rsplit(['$', '/', '.'])
                            .next()
                            .unwrap_or(type_name);
                        let candidate = format!("{receiver_class}${simple}");
                        if self.program.class_by_internal(&candidate).is_some() {
                            candidate
                        } else {
                            type_name.clone()
                        }
                    } else {
                        type_name.clone()
                    }
                } else {
                    type_name.clone()
                };
                let type_name = &effective_type;
                let target_outer = self
                    .program
                    .class_by_internal(type_name)
                    .and_then(|class| class.outer_field.as_ref().map(|_| class.outer.clone()))
                    .flatten();
                let captured: Vec<crate::model::CaptureVar> = self
                    .program
                    .class_by_internal(type_name)
                    .map(|class| class.captured_vars.clone())
                    .unwrap_or_default();
                let mut arg_types: Vec<JType> =
                    args.iter().map(|arg| self.expr_type(arg)).collect();
                if let Some(outer) = &target_outer {
                    arg_types.insert(0, JType::Object(outer.clone()));
                }
                for cap in &captured {
                    arg_types.push(cap.ty.clone());
                }
                let class_index = self.pool.class(type_name);
                let new_pc = self.code.len() as u32;
                let uninit = VType::Uninitialized(new_pc as u16);
                self.emit_u2(0xbb, class_index);
                self.push_stack(uninit.clone());
                self.emit_op(0x59);
                self.push_stack(uninit);
                if let Some(outer) = &target_outer {
                    if let Some(receiver) = receiver {
                        let skip_null_check = matches!(receiver.as_ref(), Expr::New { .. });
                        self.emit_expr_as(receiver, &JType::Object(outer.clone()));
                        if !skip_null_check {
                            self.emit_op(0x59);
                            if let Some(top) = self.stack.last() {
                                self.push_stack(top.clone());
                            }
                            let require = self.pool.methodref(
                                "java/util/Objects",
                                "requireNonNull",
                                "(Ljava/lang/Object;)Ljava/lang/Object;",
                            );
                            self.pop_stack();
                            self.emit_u2(0xb8, require);
                            self.push_stack(VType::Object("java/lang/Object".into()));
                            self.pop_stack();
                            self.emit_op(0x57);
                        }
                    } else {
                        let target_is_local = self
                            .program
                            .class_by_internal(type_name)
                            .is_some_and(|class| class.is_local);
                        let use_this = !target_is_local
                            && self.method.flags & ACC_STATIC == 0
                            && !(self.method.is_constructor && !self.this_initialized)
                            && self.program.is_assignable(
                                &JType::Object(self.class.internal_name.clone()),
                                &JType::Object(outer.clone()),
                            );
                        if use_this {
                            self.emit_op(0x2a);
                            self.push_stack(self.current_this_vtype());
                        } else if !self.emit_enclosing_instance(outer) {
                            self.emit_int(0);
                            self.pop_stack();
                            self.emit_op(0x01);
                            self.push_stack(VType::Null);
                        }
                    }
                }
                let ctor = self
                    .program
                    .resolve_constructor(type_name, &arg_types)
                    .or_else(|| {
                        external_method_info(self.program, type_name, "<init>", &arg_types, false)
                    });
                let descriptor = ctor.as_ref().map_or_else(
                    || make_ctor_descriptor(&arg_types),
                    |info| info.descriptor.clone(),
                );
                let user_params: Vec<JType> = ctor
                    .as_ref()
                    .map(|m| {
                        let start = usize::from(target_outer.is_some() && !m.params.is_empty());
                        let end = m.params.len().saturating_sub(captured.len());
                        m.params[start.min(end)..end].to_vec()
                    })
                    .unwrap_or_default();
                let pack_varargs = self.should_pack_varargs(ctor.as_ref(), args, &user_params);
                self.emit_invocation_args(
                    args,
                    Some(&user_params),
                    pack_varargs,
                    ctor.as_ref().is_some_and(|info| info.varargs_generic),
                    &[],
                    None,
                );
                if !captured.is_empty() {
                    let line = expr.line();
                    for cap in &captured {
                        let value_expr = Expr::Name(cap.source.clone(), line);
                        self.emit_expr_as(&value_expr, &cap.ty);
                    }
                }
                let methodref = self.pool.methodref(type_name, "<init>", &descriptor);
                let pop_args = descriptor_param_count(&descriptor);
                for _ in 0..=pop_args {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
                let initialized = VType::Object(type_name.clone());
                for slot in &mut self.stack {
                    if *slot == VType::Uninitialized(new_pc as u16) {
                        *slot = initialized.clone();
                    }
                }
                JType::Object(type_name.clone())
            }
            Expr::NewArray {
                element,
                dims,
                init,
                ..
            } => {
                let count = if dims.is_empty() {
                    usize::from(init.is_some())
                } else {
                    dims.len()
                };
                let mut array_ty = element.clone();
                for _ in 0..count {
                    array_ty = JType::Array(Box::new(array_ty));
                }
                if let Some(elements) = init {
                    self.emit_int(elements.len() as i32);
                    self.emit_new_array(element);
                    self.emit_array_init_body(element, elements);
                } else if dims.len() == 1 {
                    if let Some(Some(size)) = dims.first() {
                        self.emit_expr_as(size, &JType::Int);
                        self.emit_new_array(element);
                    } else {
                        self.emit_int(0);
                        self.emit_new_array(element);
                    }
                } else if !dims.is_empty() {
                    let all_sized = dims.iter().all(Option::is_some);
                    if all_sized {
                        for size in dims.iter().flatten() {
                            self.emit_expr_as(size, &JType::Int);
                        }
                        let class_index = self.pool.class(&array_ty.descriptor());
                        self.emit_u2(0xc5, class_index);
                        self.code.push(dims.len() as u8);
                        for _ in dims {
                            self.pop_stack();
                        }
                        self.push_stack(VType::from_jtype(&array_ty));
                    } else {
                        self.emit_int(0);
                        self.emit_new_array(element);
                    }
                }
                array_ty
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element_ty = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                self.emit_expr_typed(array);
                self.emit_expr_as(index, &JType::Int);
                self.pop_stack();
                self.pop_stack();
                self.emit_op(array_load_opcode(&element_ty));
                self.push_stack(VType::from_jtype(&element_ty));
                element_ty
            }
            Expr::ArrayInit { elements, .. } => {
                let element = JType::Object("java/lang/Object".into());
                self.emit_int(elements.len() as i32);
                self.emit_new_array(&element);
                self.emit_array_init_body(&element, elements);
                JType::Array(Box::new(element))
            }
            Expr::Instanceof { value, ty, .. } => {
                self.emit_expr(value);
                self.pop_stack();
                let target_name = match ty {
                    JType::Object(name) => name.clone(),
                    _ => ty.descriptor(),
                };
                let index = self.pool.class(&target_name);
                self.emit_u2(0xc1, index);
                self.push_stack(VType::Int);
                JType::Boolean
            }
            Expr::Unary { op, expr, .. } => self.emit_unary(*op, expr),
            Expr::Binary { .. } => self.emit_binary_expr(expr),
            Expr::Assign { op, lhs, rhs, .. } => self.emit_assignment(*op, lhs, rhs, false),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let result_ty = self.expr_type(expr);
                if let Some(condition) = self.eval_const_int(cond) {
                    if condition != 0 {
                        self.emit_expr_as(then_expr, &result_ty);
                    } else {
                        self.emit_expr_as(else_expr, &result_ty);
                    }
                    return result_ty;
                }
                let else_label = self.new_label();
                let end_label = self.new_label();
                self.set_line(cond.line());
                self.emit_cond_false(cond, else_label);
                self.set_line(then_expr.line());
                self.emit_expr_as(then_expr, &result_ty);
                self.emit_goto_chain_follow(end_label);
                self.place_label(else_label);
                self.set_line(else_expr.line());
                self.emit_expr_as(else_expr, &result_ty);
                self.place_label(end_label);
                result_ty
            }
            Expr::Cast {
                ty,
                extra_bounds,
                expr,
                ..
            } => {
                if let Expr::Call {
                    callee, args, line, ..
                } = expr.as_ref()
                    && self.signature_polymorphic_target(callee, args).is_some()
                {
                    self.emit_call_ctx(callee, args, *line, Some(ty.clone()));
                    return ty.clone();
                }
                let source_ty = self.expr_type(expr);
                let actual_source = self.emit_expr(expr);
                if !extra_bounds.is_empty() {
                    for bound in extra_bounds {
                        if bound.is_reference() {
                            let target_descriptor = bound.descriptor();
                            let target_name = match bound {
                                JType::Object(name) => name.as_str(),
                                _ => target_descriptor.as_str(),
                            };
                            let class_index = self.pool.class(target_name);
                            self.emit_u2(0xc0, class_index);
                        }
                    }
                    if ty.is_reference() {
                        let target_descriptor = ty.descriptor();
                        let target_name = match ty {
                            JType::Object(name) => name.as_str(),
                            _ => target_descriptor.as_str(),
                        };
                        let class_index = self.pool.class(target_name);
                        self.emit_u2(0xc0, class_index);
                    }
                    if let Some(top) = self.stack.last_mut() {
                        *top = VType::from_jtype(ty);
                    }
                } else if (source_ty == JType::Null || actual_source == JType::Null)
                    && ty.is_reference()
                    && !matches!(ty, JType::Object(name) if name == "java/lang/Object")
                {
                    let target_descriptor = ty.descriptor();
                    let target_name = match ty {
                        JType::Object(name) => name.as_str(),
                        _ => target_descriptor.as_str(),
                    };
                    let class_index = self.pool.class(target_name);
                    self.emit_u2(0xc0, class_index);
                    if let Some(top) = self.stack.last_mut() {
                        *top = VType::from_jtype(ty);
                    }
                } else {
                    self.emit_cast_conversion(&actual_source, ty);
                }
                ty.clone()
            }
        }
    }

    fn emit_expr_as(&mut self, expr: &Expr, target: &JType) {
        if let Expr::ArrayInit { elements, .. } = expr
            && let JType::Array(element) = target
        {
            self.emit_int(elements.len() as i32);
            self.emit_new_array(element);
            self.emit_array_init_body(element, elements);
            return;
        }
        let box_target_source = self.expr_type(expr);
        if let JType::Object(wrapper) = target
            && let Some(target_prim) = unboxed_type(target)
            && !box_target_source.is_reference()
            && box_target_source != target_prim
            && let Some(value) = self.const_eval(expr)
            && let Some(coerced) = coerce_const(value, &box_target_source, &target_prim)
        {
            self.emit_constant_class_refs(expr);
            self.emit_const_value(&coerced);
            self.emit_box_to_wrapper(wrapper, &target_prim, expr.line());
            return;
        }
        let ternary_source = self.expr_type(expr);
        let then_source_type = if let Expr::Ternary { then_expr, .. } = expr {
            self.expr_type(then_expr)
        } else {
            ternary_source.clone()
        };
        let else_source_type = if let Expr::Ternary { else_expr, .. } = expr {
            self.expr_type(else_expr)
        } else {
            ternary_source.clone()
        };
        if let Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } = expr
            && ternary_source.is_reference()
            && target.is_reference()
            && ternary_source != *target
            && self.eval_const_int(cond).is_none()
        {
            let else_label = self.new_label();
            let end_label = self.new_label();
            self.set_line(cond.line());
            self.emit_cond_false(cond, else_label);
            self.set_line(then_expr.line());
            self.emit_expr_as(then_expr, target);
            self.emit_goto_chain_follow(end_label);
            self.place_label(else_label);
            self.set_line(else_expr.line());
            self.emit_expr_as(else_expr, target);
            self.place_label(end_label);
            let both_assignable_to_target = self.program.is_assignable(&then_source_type, target)
                && self.program.is_assignable(&else_source_type, target);
            if !both_assignable_to_target {
                if let Some(top) = self.stack.last().cloned() {
                    let merged = vtype_to_jtype(&top);
                    if merged != *target {
                        self.convert_stack_line(&merged, target, Some(expr.line()));
                    }
                }
            }
            return;
        }
        let source = self.expr_type(expr);
        if source != *target
            && let Some(value) = self.const_eval(expr)
            && let Some(coerced) = coerce_const(value, &source, target)
        {
            self.emit_constant_class_refs(expr);
            self.emit_const_value(&coerced);
            return;
        }
        let actual_source = self.emit_expr(expr);
        if !target.is_reference()
            && actual_source.is_reference()
            && source.is_reference()
            && unboxed_type(&source).is_some()
        {
            if actual_source != source {
                self.convert_stack_line(&actual_source, &source, Some(expr.line()));
            }
            self.convert_stack_line(&source, target, Some(expr.line()));
        } else {
            self.convert_stack_line(&actual_source, target, Some(expr.line()));
        }
    }

    fn emit_box_to_wrapper(&mut self, wrapper: &str, primitive: &JType, line: u32) {
        let descriptor = format!("({})L{wrapper};", primitive.descriptor());
        let value_of = self.pool.methodref(wrapper, "valueOf", &descriptor);
        self.pop_stack();
        if line != 0 {
            self.set_line(line);
        }
        self.emit_u2(0xb8, value_of);
        self.push_stack(VType::Object(wrapper.to_string()));
    }

    fn emit_new_array(&mut self, element: &JType) {
        self.pop_stack();
        let array_ty = JType::Array(Box::new(element.clone()));
        let primitive_code = match element {
            JType::Boolean => Some(4u8),
            JType::Char => Some(5),
            JType::Float => Some(6),
            JType::Double => Some(7),
            JType::Byte => Some(8),
            JType::Short => Some(9),
            JType::Int => Some(10),
            JType::Long => Some(11),
            _ => None,
        };
        if let Some(code) = primitive_code {
            self.emit_u1(0xbc, code);
        } else {
            let class_name = match element {
                JType::Object(name) => name.clone(),
                _ => element.descriptor(),
            };
            let index = self.pool.class(&class_name);
            self.emit_u2(0xbd, index);
        }
        self.push_stack(VType::from_jtype(&array_ty));
    }

    fn emit_array_init_body(&mut self, element: &JType, elements: &[Expr]) {
        let array_ty = JType::Array(Box::new(element.clone()));
        let array_vtype = VType::from_jtype(&array_ty);
        for (index, value) in elements.iter().enumerate() {
            self.emit_op(0x59);
            self.push_stack(array_vtype.clone());
            self.emit_int(index as i32);
            self.emit_expr_as(value, element);
            self.pop_stack();
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_store_opcode(element));
        }
    }

    fn emit_expr_void(&mut self, expr: &Expr) {
        if let Expr::Call {
            callee, args, line, ..
        } = expr
            && self.signature_polymorphic_target(callee, args).is_some()
        {
            self.emit_call_ctx(callee, args, *line, Some(JType::Void));
            return;
        }
        match expr {
            Expr::Assign { op, lhs, rhs, .. } => {
                self.emit_assignment(*op, lhs, rhs, true);
                return;
            }
            Expr::Unary {
                op: op @ (UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec),
                expr: inner,
                ..
            } => {
                self.emit_inc_dec(*op, inner, true);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        if ty != JType::Void {
            if ty.is_wide() {
                self.emit_op(0x58);
                self.pop_stack();
            } else {
                self.emit_op(0x57);
                self.pop_stack();
            }
        }
    }

    fn emit_arguments(&mut self, args: &[Expr], params: Option<&[JType]>) {
        for (index, arg) in args.iter().enumerate() {
            if let Some(param) = params.and_then(|params| params.get(index)) {
                self.emit_expr_as(arg, param);
            } else {
                let ty = self.emit_expr(arg);
                if ty.is_wide() {
                    // stack already tracks wide slots
                }
            }
        }
    }

    fn should_pack_varargs(
        &self,
        info: Option<&MethodInfo>,
        args: &[Expr],
        params: &[JType],
    ) -> bool {
        let Some(info) = info else {
            return false;
        };
        info.flags & crate::model::ACC_VARARGS != 0
            && !params.is_empty()
            && (args.len() != params.len()
                || !args.last().is_some_and(|last| {
                    self.program
                        .is_assignable(&self.expr_type(last), params.last().unwrap())
                }))
    }

    fn emit_invocation_args(
        &mut self,
        args: &[Expr],
        params: Option<&[JType]>,
        pack_varargs: bool,
        varargs_generic: bool,
        explicit_type_args: &[JType],
        element_override: Option<JType>,
    ) {
        if !pack_varargs {
            self.emit_arguments(args, params);
            return;
        }
        let params = params.unwrap_or(&[]);
        let fixed = params.len().saturating_sub(1);
        let fixed_count = fixed.min(args.len());
        let fixed_params: Vec<JType> = params[..fixed].to_vec();
        self.emit_arguments(&args[..fixed_count], Some(&fixed_params[..fixed_count]));
        let mut element = match params.last() {
            Some(JType::Array(element)) => (**element).clone(),
            _ => JType::Object("java/lang/Object".into()),
        };
        let extra = &args[fixed_count..];
        let mut inferred_override = element_override;
        if matches!(&element, JType::Object(name) if name == "java/lang/Object")
            && explicit_type_args.len() == 1
            && explicit_type_args[0].is_reference()
        {
            element = explicit_type_args[0].clone();
            inferred_override = None;
        }
        if let Some(override_element) = inferred_override {
            element = override_element;
        } else if varargs_generic
            && matches!(&element, JType::Object(name) if name == "java/lang/Object")
            && !extra.is_empty()
        {
            let mut boxed: Vec<JType> = Vec::new();
            let mut all_reference = true;
            for arg in extra {
                let ty = self.expr_type(arg);
                if matches!(ty, JType::Null) {
                    continue;
                }
                let ty = box_if_primitive(&ty);
                if !ty.is_reference() {
                    all_reference = false;
                    break;
                }
                boxed.push(ty);
            }
            if all_reference && !boxed.is_empty() {
                let common = self.common_supertype_of(&boxed);
                let use_common = match &common {
                    JType::Object(name) => name != "java/lang/Object",
                    JType::Array(_) => true,
                    _ => false,
                };
                if use_common {
                    element = common;
                }
            }
        }
        self.emit_int(extra.len() as i32);
        self.emit_new_array(&element);
        let array_ty = JType::Array(Box::new(element.clone()));
        let array_vtype = VType::from_jtype(&array_ty);
        for (index, arg) in extra.iter().enumerate() {
            self.emit_op(0x59);
            self.push_stack(array_vtype.clone());
            self.emit_int(index as i32);
            self.emit_expr_as(arg, &element);
            self.pop_stack();
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_store_opcode(&element));
        }
    }

    fn emit_int(&mut self, value: i32) {
        match value {
            -1 => self.emit_op(0x02),
            0..=5 => self.emit_op(0x03 + value as u8),
            -128..=127 => self.emit_u1(0x10, value as i8 as u8),
            -32768..=32767 => self.emit_u2(0x11, value as i16 as u16),
            _ => {
                let index = self.pool.integer(value);
                self.emit_ldc(index);
            }
        }
        self.push_stack(VType::Int);
    }

    fn emit_long(&mut self, value: i64) {
        match value {
            0 => self.emit_op(0x09),
            1 => self.emit_op(0x0a),
            _ => {
                let index = self.pool.long(value);
                self.emit_u2(0x14, index);
            }
        }
        self.push_stack(VType::Long);
    }

    fn emit_float(&mut self, bits: u32) {
        if bits == 0 {
            self.emit_op(0x0b);
        } else if bits == 1.0f32.to_bits() {
            self.emit_op(0x0c);
        } else if bits == 2.0f32.to_bits() {
            self.emit_op(0x0d);
        } else {
            let index = self.pool.float(bits);
            self.emit_ldc(index);
        }
        self.push_stack(VType::Float);
    }

    fn emit_double(&mut self, bits: u64) {
        if bits == 0 {
            self.emit_op(0x0e);
        } else if bits == 1.0f64.to_bits() {
            self.emit_op(0x0f);
        } else {
            let index = self.pool.double(bits);
            self.emit_u2(0x14, index);
        }
        self.push_stack(VType::Double);
    }

    fn emit_load(&mut self, ty: &JType, slot: u16) {
        let value_type = VType::from_jtype(ty);
        let opcode = if ty.is_int_like() || ty == &JType::Boolean {
            if slot <= 3 {
                self.emit_op(0x1a + slot as u8);
            } else {
                self.emit_u1(0x15, slot as u8);
            }
            VType::Int
        } else if *ty == JType::Long {
            if slot <= 3 {
                self.emit_op(0x1e + slot as u8);
            } else {
                self.emit_u1(0x16, slot as u8);
            }
            VType::Long
        } else if *ty == JType::Float {
            if slot <= 3 {
                self.emit_op(0x22 + slot as u8);
            } else {
                self.emit_u1(0x17, slot as u8);
            }
            VType::Float
        } else if *ty == JType::Double {
            if slot <= 3 {
                self.emit_op(0x26 + slot as u8);
            } else {
                self.emit_u1(0x18, slot as u8);
            }
            VType::Double
        } else {
            if slot <= 3 {
                self.emit_op(0x2a + slot as u8);
            } else {
                self.emit_u1(0x19, slot as u8);
            }
            VType::Object(
                ty.class_name()
                    .map_or_else(|| ty.descriptor(), ToString::to_string),
            )
        };
        let mut value_type = value_type;
        if slot == 0
            && self.method.is_constructor
            && self.method.flags & ACC_STATIC == 0
            && !self.this_initialized
            && matches!(ty, JType::Object(_))
        {
            value_type = VType::UninitializedThis;
        }
        self.push_stack(if value_type == VType::Null {
            VType::Null
        } else {
            value_type
        });
        let _ = opcode;
    }

    fn emit_store(&mut self, ty: &JType, slot: u16) {
        if ty.is_int_like() || *ty == JType::Boolean {
            if slot <= 3 {
                self.emit_op(0x3b + slot as u8);
            } else {
                self.emit_u1(0x36, slot as u8);
            }
        } else if *ty == JType::Long {
            if slot <= 3 {
                self.emit_op(0x3f + slot as u8);
            } else {
                self.emit_u1(0x37, slot as u8);
            }
        } else if *ty == JType::Float {
            if slot <= 3 {
                self.emit_op(0x43 + slot as u8);
            } else {
                self.emit_u1(0x38, slot as u8);
            }
        } else if *ty == JType::Double {
            if slot <= 3 {
                self.emit_op(0x47 + slot as u8);
            } else {
                self.emit_u1(0x39, slot as u8);
            }
        } else {
            if slot <= 3 {
                self.emit_op(0x4b + slot as u8);
            } else {
                self.emit_u1(0x3a, slot as u8);
            }
        }
        self.mark_defined_range(slot, ty.slots());
        let pc = self.code.len() as u32;
        for local in &mut self.locals {
            if local.start == u32::MAX && local.slot == slot && !local.is_constant {
                local.start = pc;
            }
        }
        self.pop_stack();
    }

    fn convert_stack(&mut self, from: &JType, to: &JType) {
        self.convert_stack_line(from, to, None);
    }

    fn convert_stack_line(&mut self, from: &JType, to: &JType, line: Option<u32>) {
        if from == to || from == &JType::Void || to == &JType::Void {
            if from.is_int_like() && to.is_int_like() {
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Int;
                }
            }
            return;
        }
        if from.is_int_like() && to.is_int_like() {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        let wrapper = match from {
            JType::Boolean => Some("java/lang/Boolean"),
            JType::Byte => Some("java/lang/Byte"),
            JType::Short => Some("java/lang/Short"),
            JType::Char => Some("java/lang/Character"),
            JType::Int => Some("java/lang/Integer"),
            JType::Long => Some("java/lang/Long"),
            JType::Float => Some("java/lang/Float"),
            JType::Double => Some("java/lang/Double"),
            _ => None,
        };
        if let (Some(source_wrapper), JType::Object(target_name)) = (wrapper, to) {
            let (wrapper_name, target_prim) = match unboxed_type(to) {
                Some(target_prim) => (target_name.as_str(), target_prim),
                None => (source_wrapper, from.clone()),
            };
            if *from != target_prim {
                self.emit_cast_conversion(from, &target_prim);
            }
            self.emit_box_to_wrapper(wrapper_name, &target_prim, line.unwrap_or(0));
            return;
        }
        if from.is_reference() && !to.is_reference() && *to != JType::Void {
            if let JType::Object(source_name) = from
                && let Some(source_prim) = unboxed_type(from)
            {
                let (method, descriptor) = match source_prim {
                    JType::Boolean => ("booleanValue", "()Z"),
                    JType::Byte => ("byteValue", "()B"),
                    JType::Short => ("shortValue", "()S"),
                    JType::Char => ("charValue", "()C"),
                    JType::Int => ("intValue", "()I"),
                    JType::Long => ("longValue", "()J"),
                    JType::Float => ("floatValue", "()F"),
                    JType::Double => ("doubleValue", "()D"),
                    _ => return,
                };
                let methodref = self.pool.methodref(source_name, method, descriptor);
                self.pop_stack();
                if let Some(line) = line {
                    self.set_line(line);
                }
                self.emit_u2(0xb6, methodref);
                self.push_stack(VType::from_jtype(&source_prim));
                if source_prim != *to {
                    self.convert_stack(&source_prim, to);
                }
                return;
            }
            let wrapper_name = match to {
                JType::Boolean => "java/lang/Boolean",
                JType::Byte => "java/lang/Byte",
                JType::Short => "java/lang/Short",
                JType::Char => "java/lang/Character",
                JType::Int => "java/lang/Integer",
                JType::Long => "java/lang/Long",
                JType::Float => "java/lang/Float",
                JType::Double => "java/lang/Double",
                _ => return,
            };
            let primitive = unboxed_type(&JType::Object(wrapper_name.to_string()))
                .unwrap_or_else(|| to.clone());
            let class_index = self.pool.class(wrapper_name);
            self.emit_u2(0xc0, class_index);
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Object(wrapper_name.to_string());
            }
            let (method, descriptor) = match to {
                JType::Boolean => ("booleanValue", "()Z"),
                JType::Byte => ("byteValue", "()B"),
                JType::Short => ("shortValue", "()S"),
                JType::Char => ("charValue", "()C"),
                JType::Int => ("intValue", "()I"),
                JType::Long => ("longValue", "()J"),
                JType::Float => ("floatValue", "()F"),
                JType::Double => ("doubleValue", "()D"),
                _ => return,
            };
            let methodref = self.pool.methodref(wrapper_name, method, descriptor);
            self.pop_stack();
            if let Some(line) = line {
                self.set_line(line);
            }
            self.emit_u2(0xb6, methodref);
            self.push_stack(VType::from_jtype(&primitive));
            if primitive != *to {
                self.convert_stack(&primitive, to);
            }
            return;
        }
        if from.is_reference()
            && to.is_reference()
            && from != to
            && !self.program.is_assignable(from, to)
        {
            let target_descriptor = to.descriptor();
            let target_name = match to {
                JType::Object(name) => name.as_str(),
                _ => target_descriptor.as_str(),
            };
            let class_index = self.pool.class(target_name);
            self.emit_u2(0xc0, class_index);
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
            return;
        }
        let opcode = match (from, to) {
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Long,
            ) => Some(0x85),
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Float,
            ) => Some(0x86),
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Double,
            ) => Some(0x87),
            (
                JType::Long,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x88),
            (JType::Long, JType::Float) => Some(0x89),
            (JType::Long, JType::Double) => Some(0x8a),
            (
                JType::Float,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x8b),
            (JType::Float, JType::Long) => Some(0x8c),
            (JType::Float, JType::Double) => Some(0x8d),
            (
                JType::Double,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x8e),
            (JType::Double, JType::Long) => Some(0x8f),
            (JType::Double, JType::Float) => Some(0x90),
            _ => None,
        };
        if let Some(opcode) = opcode {
            self.emit_op(opcode);
            self.pop_stack();
            self.push_stack(VType::from_jtype(to));
        } else if from.is_int_like() {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
        }
    }

    // ------------------------------------------------------------------
    // Operators and conditions
    // ------------------------------------------------------------------

    fn emit_binary_expr(&mut self, expr: &Expr) -> JType {
        if let Expr::Binary { op, lhs, rhs, .. } = expr
            && *op == BinOp::Add
            && (is_string(&self.expr_type(lhs)) || is_string(&self.expr_type(rhs)))
        {
            return self.emit_string_concat(lhs, rhs);
        }
        if let Expr::Binary { op, lhs, rhs, .. } = expr {
            match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::AndAnd
                | BinOp::OrOr => {
                    let false_label = self.new_label();
                    let end_label = self.new_label();
                    self.emit_cond_false(expr, false_label);
                    self.emit_op(0x04);
                    self.push_stack(VType::Int);
                    self.emit_goto(end_label);
                    self.place_label(false_label);
                    self.emit_op(0x03);
                    self.push_stack(VType::Int);
                    self.place_label(end_label);
                    return JType::Boolean;
                }
                _ => {}
            }
            let result_ty = self.expr_type(expr);
            if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Ushr) {
                let lhs_ty = self.expr_type(lhs);
                let lhs_operand = if lhs_ty.is_reference() {
                    unboxed_type(&lhs_ty).unwrap_or(lhs_ty)
                } else {
                    lhs_ty
                };
                let result_ty = if lhs_operand == JType::Long {
                    JType::Long
                } else {
                    JType::Int
                };
                self.emit_expr_as(lhs, &result_ty);
                let _rhs_ty = self.expr_type(rhs);
                self.emit_expr_as(rhs, &JType::Int);
                // Shift amount is int; stack top is int.
                self.pop_stack(); // shift amount
                let lhs_stack = self.pop_stack();
                let opcode = match (op, &result_ty) {
                    (BinOp::Shl, JType::Long) => 0x79,
                    (BinOp::Shr, JType::Long) => 0x7b,
                    (BinOp::Ushr, JType::Long) => 0x7d,
                    (BinOp::Shl, _) => 0x78,
                    (BinOp::Shr, _) => 0x7a,
                    (BinOp::Ushr, _) => 0x7c,
                    _ => unreachable!(),
                };
                let _ = lhs_stack;
                self.emit_op(opcode);
                self.push_stack(VType::from_jtype(&result_ty));
                return result_ty;
            }
            let left_ty = self.expr_type(lhs);
            let right_ty = self.expr_type(rhs);
            if matches!(op, BinOp::And | BinOp::Or | BinOp::Xor)
                && left_ty == JType::Boolean
                && right_ty == JType::Boolean
            {
                self.emit_expr(lhs);
                self.emit_expr(rhs);
                self.pop_stack();
                self.pop_stack();
                let opcode = match op {
                    BinOp::And => 0x7e,
                    BinOp::Or => 0x80,
                    BinOp::Xor => 0x82,
                    _ => unreachable!(),
                };
                self.emit_op(opcode);
                self.push_stack(VType::Int);
                return JType::Boolean;
            }
            self.emit_expr_as(lhs, &result_ty);
            self.emit_expr_as(rhs, &result_ty);
            self.pop_stack();
            self.pop_stack();
            let opcode = binary_opcode(*op, &result_ty);
            self.emit_op(opcode);
            self.push_stack(VType::from_jtype(&result_ty));
            return result_ty;
        }
        JType::Int
    }

    fn emit_string_concat(&mut self, lhs: &Expr, rhs: &Expr) -> JType {
        let mut parts: Vec<&Expr> = Vec::new();
        self.flatten_concat(lhs, &mut parts);
        self.flatten_concat(rhs, &mut parts);
        self.emit_concat_parts(&parts, &JType::Object("java/lang/String".into()), false)
    }

    fn emit_concat_parts(
        &mut self,
        parts: &[&Expr],
        return_ty: &JType,
        first_on_stack: bool,
    ) -> JType {
        let mut recipe = String::new();
        let mut dynamic_exprs: Vec<&Expr> = Vec::new();
        let mut dynamic_already: Vec<bool> = Vec::new();
        let mut dynamic_convert: Vec<bool> = Vec::new();
        let mut dynamic_raw: Vec<bool> = Vec::new();
        let mut arg_types: Vec<JType> = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let already_loaded = index == 0 && first_on_stack;
            if !already_loaded {
                if matches!(part, Expr::NullLit(_)) {
                    recipe.push_str("null");
                    continue;
                }
                if let Some(value) = self.lowered_const_value(part) {
                    let part_ty = self.expr_type(part);
                    if let Some(text) = const_display(&value, &part_ty) {
                        if text.is_empty() {
                            continue;
                        }
                        if text.contains('\u{0001}') || text.contains('\u{0002}') {
                            recipe.push('\u{0002}');
                        } else {
                            recipe.push_str(&text);
                        }
                        continue;
                    }
                }
            }
            recipe.push('\u{0001}');
            let (ty, raw) = self.concat_part_type(part);
            let convert = ty.is_reference() && !is_string_concat_reference(&ty);
            let arg_ty = if convert {
                JType::Object("java/lang/String".into())
            } else {
                ty
            };
            arg_types.push(arg_ty);
            dynamic_exprs.push(part);
            dynamic_already.push(already_loaded);
            dynamic_convert.push(convert);
            dynamic_raw.push(raw);
        }
        for index in 0..dynamic_exprs.len() {
            let expr = dynamic_exprs[index];
            if !dynamic_already[index] {
                let saved_raw = self.raw_field_access;
                self.raw_field_access = dynamic_raw[index];
                self.emit_expr(expr);
                self.raw_field_access = saved_raw;
            }
            if dynamic_convert[index] {
                let value_of = self.pool.methodref(
                    "java/lang/String",
                    "valueOf",
                    "(Ljava/lang/Object;)Ljava/lang/String;",
                );
                self.pop_stack();
                self.emit_u2(0xb8, value_of);
                self.push_stack(VType::Object("java/lang/String".into()));
            }
        }
        let mut descriptor = String::from("(");
        for ty in &arg_types {
            descriptor.push_str(&ty.descriptor());
        }
        descriptor.push(')');
        descriptor.push_str(&return_ty.descriptor());
        let bootstrap = BootstrapMethod::StringConcat {
            recipe: recipe.clone(),
        };
        let bootstrap_index = if let Some(index) = self
            .bootstraps
            .iter()
            .position(|existing| existing == &bootstrap)
        {
            index as u16
        } else {
            let index = self.bootstraps.len() as u16;
            self.bootstraps.push(bootstrap);
            index
        };
        let indy =
            self.pool
                .invoke_dynamic(bootstrap_index, "makeConcatWithConstants", &descriptor);
        for _ in &arg_types {
            self.pop_stack();
        }
        self.emit_u2(0xba, indy);
        self.code.extend_from_slice(&[0, 0]);
        self.push_stack(VType::from_jtype(return_ty));
        return_ty.clone()
    }

    fn emit_string_concat_with_lhs(&mut self, lhs: &Expr, rhs: &Expr, target_ty: &JType) -> JType {
        let mut parts: Vec<&Expr> = Vec::new();
        parts.push(lhs);
        self.flatten_concat(rhs, &mut parts);
        self.emit_concat_parts(&parts, target_ty, true)
    }

    fn emit_switch_instruction(
        &mut self,
        keyed: &[(i64, usize)],
        case_labels: &[usize],
        default_label: usize,
    ) {
        let mut keyed: Vec<(i64, usize)> = keyed.to_vec();
        keyed.sort_by_key(|(value, _)| *value);
        keyed.dedup_by_key(|(value, _)| *value);
        let min_key = keyed.first().map_or(0, |(value, _)| *value);
        let max_key = keyed.last().map_or(0, |(value, _)| *value);
        let span = max_key - min_key + 1;
        let nlabels = keyed.len() as i64;
        let table_space = 4_i64.saturating_add(span);
        let lookup_space = 3_i64.saturating_add(2 * nlabels);
        let use_table = nlabels > 0
            && table_space.saturating_add(9) <= lookup_space.saturating_add(3 * nlabels);
        self.flush_line();
        let switch_pc = self.code.len() as u32;
        let opcode = if use_table { 0xaa } else { 0xab };
        self.code.push(opcode);
        while self.code.len() % 4 != 0 {
            self.code.push(0);
        }
        self.code.extend_from_slice(&[0, 0, 0, 0]);
        let default_position = self.code.len() - 4;
        self.switch_fixups.push(SwitchFixup {
            position: default_position,
            switch_pc,
            label: default_label,
        });
        if use_table {
            self.code.extend_from_slice(&(min_key as i32).to_be_bytes());
            self.code.extend_from_slice(&(max_key as i32).to_be_bytes());
            for value in min_key..=max_key {
                let target = keyed
                    .iter()
                    .find(|(key, _)| *key == value)
                    .map_or(default_label, |(_, index)| case_labels[*index]);
                let position = self.code.len();
                self.code.extend_from_slice(&[0, 0, 0, 0]);
                self.switch_fixups.push(SwitchFixup {
                    position,
                    switch_pc,
                    label: target,
                });
            }
        } else {
            self.code
                .extend_from_slice(&(keyed.len() as i32).to_be_bytes());
            for (value, index) in &keyed {
                self.code.extend_from_slice(&(*value as i32).to_be_bytes());
                let position = self.code.len();
                self.code.extend_from_slice(&[0, 0, 0, 0]);
                self.switch_fixups.push(SwitchFixup {
                    position,
                    switch_pc,
                    label: case_labels[*index],
                });
            }
        }
    }

    fn type_switch_bootstrap(&mut self, args: alloc::vec::Vec<String>) -> u16 {
        let bootstrap = BootstrapMethod::TypeSwitch { args };
        if let Some(index) = self
            .bootstraps
            .iter()
            .position(|existing| existing == &bootstrap)
        {
            index as u16
        } else {
            let index = self.bootstraps.len() as u16;
            self.bootstraps.push(bootstrap);
            index
        }
    }

    fn emit_pattern_switch(
        &mut self,
        selector: &Expr,
        cases: &[SwitchCaseDecl],
        line: u32,
        selector_ty: &JType,
    ) {
        self.push_scope();
        let selector_slot = self.allocate_slot(selector_ty.slots());
        let start = self.code.len() as u32;
        self.declare_local("", selector_ty.clone(), selector_slot, start);
        self.set_line(line);
        self.emit_expr_as(selector, selector_ty);
        self.emit_store(selector_ty, selector_slot);
        let index_slot = self.allocate_slot(1);
        let start = self.code.len() as u32;
        self.declare_local("", JType::Int, index_slot, start);
        self.emit_int(0);
        self.emit_store(&JType::Int, index_slot);

        let case_labels: Vec<usize> = (0..cases.len()).map(|_| self.new_label()).collect();
        let end = self.new_label();
        let default_case = cases
            .iter()
            .position(|case| case.labels.iter().any(Option::is_none));
        let default_label = default_case.map_or(end, |index| case_labels[index]);
        let mut keyed: Vec<(i64, usize)> = Vec::new();
        let mut bootstrap_args: Vec<String> = Vec::new();
        let mut next_label = 0i64;
        for (case_index, case) in cases.iter().enumerate() {
            for label in case.labels.iter().flatten() {
                match label {
                    Expr::NullLit(_) => keyed.push((-1, case_index)),
                    _ => {
                        if let Some(text) = self.eval_const_string(label) {
                            keyed.push((next_label, case_index));
                            bootstrap_args.push(text);
                            next_label += 1;
                        } else if let Some(value) = self.eval_const_int(label) {
                            keyed.push((value, case_index));
                        }
                    }
                }
            }
        }
        let bootstrap_index = self.type_switch_bootstrap(bootstrap_args);
        let descriptor = alloc::format!("({}I)I", selector_ty.descriptor());
        let indy = self
            .pool
            .invoke_dynamic(bootstrap_index, "typeSwitch", &descriptor);
        let selector_frame_label = self.new_label();
        self.place_label(selector_frame_label);
        self.mark_frame_needed(selector_frame_label);
        self.emit_load(selector_ty, selector_slot);
        self.emit_load(&JType::Int, index_slot);
        self.pop_stack();
        self.pop_stack();
        self.set_line(line);
        self.emit_u2(0xba, indy);
        self.code.extend_from_slice(&[0, 0]);
        self.push_stack(VType::Int);
        self.pop_stack();
        if !cases.is_empty() {
            for &label in &case_labels {
                self.reference_label(label, Vec::new());
            }
            if default_case.is_none() {
                self.reference_label(end, Vec::new());
            }
            self.emit_switch_instruction(&keyed, &case_labels, default_label);
        }
        self.loops.push(LoopContext {
            break_label: end,
            continue_label: None,
            finalizer_depth: self.finalizers.len(),
            scope_depth: self.scopes.len(),
            is_switch: true,
        });
        for (index, case) in cases.iter().enumerate() {
            self.place_label(case_labels[index]);
            let is_last_case = index + 1 == cases.len();
            let statement_count = case.statements.len();
            for (position, statement) in case.statements.iter().enumerate() {
                if !self.reachable {
                    break;
                }
                let trailing_break = is_last_case
                    && position + 1 == statement_count
                    && matches!(statement, Stmt::Break { .. });
                if trailing_break {
                    self.reference_label(end, Vec::new());
                    self.reachable = false;
                    break;
                }
                self.emit_stmt(statement);
            }
            if case.is_arrow && !is_last_case && self.reachable {
                self.emit_goto(end);
                self.reachable = false;
            }
        }
        self.loops.pop();
        self.place_label(end);
        self.pop_scope();
    }

    fn emit_string_switch(&mut self, selector: &Expr, cases: &[SwitchCaseDecl], line: u32) {
        if cases.is_empty() {
            self.set_line(line);
            self.emit_expr(selector);
            self.emit_op(0x59);
            if let Some(top) = self.stack.last() {
                self.push_stack(top.clone());
            }
            let require = self.pool.methodref(
                "java/util/Objects",
                "requireNonNull",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
            );
            self.pop_stack();
            self.emit_u2(0xb8, require);
            self.push_stack(VType::Object("java/lang/Object".into()));
            self.pop_stack();
            self.emit_op(0x57);
            self.emit_op(0x57);
            self.pop_stack();
            return;
        }
        let switch_line = line;
        let mut hash_groups: Vec<(i32, Vec<String>)> = Vec::new();
        let mut label_positions: Vec<(String, i32)> = Vec::new();
        let mut null_case_label: Option<i32> = None;
        let mut second_cases: Vec<SwitchCaseDecl> = Vec::new();
        for (case_position, case) in cases.iter().enumerate() {
            let case_position = case_position as i32;
            let mut labels = Vec::new();
            let mut string_labels = Vec::new();
            for label in &case.labels {
                match label {
                    None => labels.push(None),
                    Some(Expr::NullLit(_)) => {
                        null_case_label = Some(case_position);
                        labels.push(Some(Expr::IntLit(case_position, switch_line)));
                    }
                    Some(expr) => {
                        if let Some(text) = self.eval_const_string(expr) {
                            string_labels.push(text);
                            labels.push(Some(Expr::IntLit(case_position, switch_line)));
                        } else {
                            labels.push(None);
                        }
                    }
                }
            }
            for text in string_labels {
                if !label_positions
                    .iter()
                    .any(|(existing, _)| existing == &text)
                {
                    label_positions.push((text.clone(), case_position));
                }
                let hash = java_string_hash(&text);
                if let Some((_, group)) = hash_groups.iter_mut().find(|(h, _)| *h == hash) {
                    if !group.contains(&text) {
                        group.push(text.clone());
                    }
                } else {
                    hash_groups.push((hash, alloc::vec![text.clone()]));
                }
            }
            if labels.is_empty() {
                labels.push(None);
            }
            second_cases.push(SwitchCaseDecl {
                labels,
                statements: case.statements.clone(),
                is_arrow: case.is_arrow,
            });
        }
        let _ = null_case_label;
        self.push_scope();
        let string_ty = JType::Object("java/lang/String".into());
        let mut s_name = "$s$switch".to_string();
        while self.active_local(&s_name).is_some() {
            s_name.push('$');
        }
        let mut tmp_name = "$tmp$switch".to_string();
        while self.active_local(&tmp_name).is_some() {
            tmp_name.push('$');
        }
        let s_slot = self.allocate_slot(1);
        self.set_line(switch_line);
        self.emit_expr_as(selector, &string_ty);
        self.emit_store(&string_ty, s_slot);
        let start = self.code.len() as u32;
        self.declare_local(&s_name, string_ty.clone(), s_slot, start);
        let tmp_slot = self.allocate_slot(1);
        self.emit_int(-1);
        self.emit_store(&JType::Int, tmp_slot);
        let start = self.code.len() as u32;
        self.declare_local(&tmp_name, JType::Int, tmp_slot, start);
        let end_first = self.new_label();
        let group_labels: Vec<usize> = (0..hash_groups.len()).map(|_| self.new_label()).collect();
        if hash_groups.is_empty() {
            self.set_line(switch_line);
            self.emit_load(&string_ty, s_slot);
            self.pop_stack();
            let hash = self.pool.methodref("java/lang/String", "hashCode", "()I");
            self.emit_u2(0xb6, hash);
            self.push_stack(VType::Int);
            self.pop_stack();
            self.emit_op(0x57);
        } else {
            self.set_line(switch_line);
            self.emit_load(&string_ty, s_slot);
            self.pop_stack();
            let hash = self.pool.methodref("java/lang/String", "hashCode", "()I");
            self.emit_u2(0xb6, hash);
            self.push_stack(VType::Int);
            self.pop_stack();
            let keyed: Vec<(i64, usize)> = hash_groups
                .iter()
                .enumerate()
                .map(|(index, (hash, _))| (i64::from(*hash), index))
                .collect();
            for &label in &group_labels {
                self.reference_label(label, Vec::new());
            }
            self.reference_label(end_first, Vec::new());
            self.emit_switch_instruction(&keyed, &group_labels, end_first);
            let group_count = hash_groups.len();
            for (group_index, (_, strings)) in hash_groups.iter().enumerate() {
                self.place_label(group_labels[group_index]);
                let is_last_group = group_index + 1 == group_count;
                let string_count = strings.len();
                for (index, text) in strings.iter().enumerate() {
                    let is_last_string = index + 1 == string_count;
                    let next_label = if is_last_string {
                        None
                    } else {
                        Some(self.new_label())
                    };
                    self.emit_load(&string_ty, s_slot);
                    let string_index = self.pool.string(text);
                    self.emit_ldc(string_index);
                    self.push_stack(VType::Object("java/lang/String".into()));
                    let equals =
                        self.pool
                            .methodref("java/lang/String", "equals", "(Ljava/lang/Object;)Z");
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_u2(0xb6, equals);
                    self.push_stack(VType::Int);
                    self.pop_stack();
                    let false_target = next_label.unwrap_or(end_first);
                    self.emit_branch(0x99, false_target);
                    let pos = label_positions
                        .iter()
                        .find(|(name, _)| name == text)
                        .map_or(0, |(_, pos)| *pos);
                    self.emit_int(pos);
                    self.emit_store(&JType::Int, tmp_slot);
                    if !is_last_string {
                        self.emit_goto(end_first);
                        self.place_label(next_label.unwrap());
                    }
                }
                if !is_last_group {
                    self.emit_goto(end_first);
                }
            }
            self.place_label(end_first);
        }
        let trivial_default_only = hash_groups.is_empty()
            && second_cases.len() == 1
            && second_cases[0].labels.iter().all(Option::is_none)
            && second_cases[0]
                .statements
                .iter()
                .all(|statement| matches!(statement, Stmt::Break { .. } | Stmt::Empty(_)));
        let synthetic_selector = Expr::Name(tmp_name, switch_line);
        let synthetic = Stmt::Switch {
            selector: synthetic_selector,
            cases: second_cases,
            line: switch_line,
        };
        self.emit_stmt(&synthetic);
        let end_pc = self.code.len() as u32;
        self.pop_scope();
        if trivial_default_only {
            for local in &mut self.locals {
                if (local.slot == s_slot || local.slot == tmp_slot) && local.end == Some(end_pc) {
                    local.end = Some(end_pc + 1);
                }
            }
        }
    }

    fn concat_part_type(&self, expr: &Expr) -> (JType, bool) {
        match expr {
            Expr::Field { receiver, name, .. } => {
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let semantic = self.semantic_field_type(Some(receiver), &field);
                    if semantic != field.ty {
                        return (field.ty, true);
                    }
                }
            }
            Expr::Name(name, _) => {
                if self.active_local(name).is_none()
                    && let Some(field) = self.lookup_field_in_current(name)
                {
                    let semantic = self.semantic_field_type(None, &field);
                    if semantic != field.ty {
                        return (field.ty, true);
                    }
                }
            }
            _ => {}
        }
        (self.expr_type(expr), false)
    }

    fn flatten_concat<'b>(&self, expr: &'b Expr, parts: &mut Vec<&'b Expr>) {
        if let Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        } = expr
        {
            if self.eval_const(expr).is_some() {
                parts.push(expr);
                return;
            }
            if is_string(&self.expr_type(lhs)) {
                self.flatten_concat(lhs, parts);
            } else {
                parts.push(lhs);
            }
            if is_string(&self.expr_type(rhs)) {
                self.flatten_concat(rhs, parts);
            } else {
                parts.push(rhs);
            }
        } else {
            parts.push(expr);
        }
    }

    fn emit_unary(&mut self, op: UnaryOp, expr: &Expr) -> JType {
        match op {
            UnaryOp::Plus => {
                let ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_reference() && unboxed_type(&ty).is_some() {
                    let prim = unboxed_type(&ty).unwrap();
                    self.convert_stack_line(&ty, &prim, Some(expr.line()));
                    if prim.is_int_like() { JType::Int } else { prim }
                } else if ty.is_int_like() {
                    JType::Int
                } else {
                    ty
                }
            }
            UnaryOp::Minus => {
                if let Expr::IntLit(value, _) = expr {
                    self.emit_int(value.wrapping_neg());
                    return JType::Int;
                }
                if let Expr::LongLit(value, _) = expr {
                    self.emit_long(value.wrapping_neg());
                    return JType::Long;
                }
                if let Expr::FloatLit(bits, _) = expr {
                    self.emit_float(bits ^ 0x8000_0000);
                    return JType::Float;
                }
                if let Expr::DoubleLit(bits, _) = expr {
                    self.emit_double(bits ^ 0x8000_0000_0000_0000);
                    return JType::Double;
                }
                let mut ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_reference() && unboxed_type(&ty).is_some() {
                    let prim = unboxed_type(&ty).unwrap();
                    self.convert_stack_line(&ty, &prim, Some(expr.line()));
                    ty = prim;
                }
                let promoted = if ty.is_int_like() {
                    JType::Int
                } else {
                    ty.clone()
                };
                if promoted == JType::Int && ty != JType::Int {
                    self.convert_stack(&ty, &JType::Int);
                }
                self.pop_stack();
                let opcode = match promoted {
                    JType::Int => 0x74,
                    JType::Long => 0x75,
                    JType::Float => 0x76,
                    JType::Double => 0x77,
                    _ => 0x74,
                };
                self.emit_op(opcode);
                self.push_stack(VType::from_jtype(&promoted));
                promoted
            }
            UnaryOp::Not => {
                let false_label = self.new_label();
                let end_label = self.new_label();
                self.emit_cond_false(
                    &Expr::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(expr.clone()),
                        line: expr.line(),
                    },
                    false_label,
                );
                self.emit_op(0x04);
                self.push_stack(VType::Int);
                self.emit_goto(end_label);
                self.place_label(false_label);
                self.emit_op(0x03);
                self.push_stack(VType::Int);
                self.place_label(end_label);
                JType::Boolean
            }
            UnaryOp::BitNot => {
                let mut ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_reference() && unboxed_type(&ty).is_some() {
                    let prim = unboxed_type(&ty).unwrap();
                    self.convert_stack_line(&ty, &prim, Some(expr.line()));
                    ty = prim;
                }
                let promoted = if ty.is_int_like() {
                    JType::Int
                } else {
                    ty.clone()
                };
                if promoted == JType::Int && ty != JType::Int {
                    self.convert_stack(&ty, &JType::Int);
                }
                if promoted == JType::Long {
                    self.emit_long(-1);
                    self.pop_stack();
                    self.emit_op(0x83); // lxor
                    self.pop_stack();
                    self.push_stack(VType::Long);
                } else {
                    self.emit_int(-1);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(0x82); // ixor
                    self.push_stack(VType::Int);
                }
                promoted
            }
            UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                self.emit_inc_dec(op, expr, false)
            }
        }
    }

    fn emit_inc_dec(&mut self, op: UnaryOp, expr: &Expr, void_context: bool) -> JType {
        let delta: i32 = if matches!(op, UnaryOp::PreDec | UnaryOp::PostDec) {
            -1
        } else {
            1
        };
        let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
        match expr {
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    if ty.is_reference() && unboxed_type(&ty).is_some() {
                        return self.emit_boxed_local_inc_dec(
                            slot,
                            &ty,
                            delta,
                            is_post,
                            void_context,
                        );
                    }
                    if ty.is_int_like() || ty == JType::Boolean {
                        if is_post && !void_context {
                            self.emit_load(&ty, slot);
                        }
                        self.emit_u1(0x84, slot as u8);
                        self.code.push(delta as i8 as u8);
                        if !is_post && !void_context {
                            self.emit_load(&ty, slot);
                        }
                        return ty;
                    }
                    if is_post {
                        let temp_slot = self.allocate_slot(ty.slots());
                        self.push_scope();
                        let start = self.code.len() as u32;
                        self.declare_local("", ty.clone(), temp_slot, start);
                        self.emit_load(&ty, slot);
                        self.emit_store(&ty, temp_slot);
                        self.emit_load(&ty, slot);
                        self.emit_inc_dec_value(&ty, delta);
                        self.emit_store(&ty, slot);
                        self.emit_load(&ty, temp_slot);
                        if void_context {
                            self.pop_stack();
                            self.emit_op(if ty.is_wide() { 0x58 } else { 0x57 });
                        }
                        self.pop_scope();
                        return ty;
                    }
                    self.emit_load(&ty, slot);
                    self.emit_inc_dec_value(&ty, delta);
                    if !void_context {
                        self.stack_dup_value(ty.is_wide());
                    }
                    self.emit_store(&ty, slot);
                    return ty;
                }
                if let Some((field, chain)) = self.lookup_field_chain(name) {
                    return self.emit_field_inc_dec(
                        &field,
                        None,
                        Some(&chain),
                        delta,
                        is_post,
                        void_context,
                    );
                }
                JType::Int
            }
            Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } => {
                if let Expr::QualifiedSuper(..) = receiver.as_ref()
                    && let Some(accessors) =
                        self.program.qualified_super_accessors.get(site_id).cloned()
                {
                    if accessors.len() >= 3 {
                        if let Some(field) = self.resolve_field_expr(receiver, name) {
                            let semantic_ty = self.semantic_field_type(Some(receiver), &field);
                            return self.emit_qualified_super_boxed_post_inc(
                                receiver,
                                &accessors,
                                &semantic_ty,
                                delta,
                                void_context,
                            );
                        }
                    } else if let Some(accessor) = accessors.first() {
                        if accessor.has_receiver {
                            self.emit_expr(receiver);
                            self.pop_stack();
                        } else {
                            self.emit_expr(receiver);
                            self.pop_stack();
                            self.emit_op(0x57);
                        }
                        let methodref = self.pool.methodref(
                            &accessor.acc_owner,
                            &accessor.name,
                            &accessor.descriptor,
                        );
                        self.emit_u2(0xb8, methodref);
                        if accessor.return_ty != JType::Void {
                            self.push_stack(VType::from_jtype(&accessor.return_ty));
                            if void_context {
                                if accessor.return_ty.is_wide() {
                                    self.emit_op(0x58);
                                } else {
                                    self.emit_op(0x57);
                                }
                                self.pop_stack();
                            }
                        }
                        return accessor.return_ty.clone();
                    }
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return self.emit_field_inc_dec(
                        &field,
                        Some(receiver.as_ref()),
                        None,
                        delta,
                        is_post,
                        void_context,
                    );
                }
                JType::Int
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                if element.is_reference() && unboxed_type(&element).is_some() {
                    self.push_scope();
                    let array_slot = self.allocate_slot(1);
                    let start = self.code.len() as u32;
                    self.declare_local("", array_ty.clone(), array_slot, start);
                    self.emit_expr(array);
                    self.emit_store(&array_ty, array_slot);
                    let index_slot = self.allocate_slot(1);
                    let start = self.code.len() as u32;
                    self.declare_local("", JType::Int, index_slot, start);
                    self.emit_expr_as(index, &JType::Int);
                    self.emit_store(&JType::Int, index_slot);
                    let old_slot = self.allocate_slot(element.slots());
                    let start = self.code.len() as u32;
                    self.declare_local("", element.clone(), old_slot, start);
                    self.emit_load(&array_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_load_opcode(&element));
                    self.push_stack(VType::from_jtype(&element));
                    self.emit_store(&element, old_slot);
                    self.emit_load(&array_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.emit_load(&array_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_load_opcode(&element));
                    self.push_stack(VType::from_jtype(&element));
                    self.emit_boxed_value_inc(&element, delta);
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_store_opcode(&element));
                    self.emit_load(&element, old_slot);
                    if void_context {
                        self.pop_stack();
                        self.emit_op(0x57);
                    }
                    self.pop_scope();
                    return element;
                }
                self.emit_expr(array);
                self.emit_expr_as(index, &JType::Int);
                self.emit_op(0x5c);
                let idx_v = self.stack.last().cloned().unwrap_or(VType::Top);
                let arr_v = self
                    .stack
                    .get(self.stack.len().saturating_sub(2))
                    .cloned()
                    .unwrap_or(VType::Top);
                self.push_stack(arr_v);
                self.push_stack(idx_v);
                self.emit_op(array_load_opcode(&element));
                self.pop_stack();
                self.pop_stack();
                self.push_stack(VType::from_jtype(&element));
                if is_post && !void_context {
                    self.stack_dup_array_value(element.is_wide());
                }
                self.emit_inc_dec_value(&element, delta);
                if !is_post && !void_context {
                    self.stack_dup_array_value(element.is_wide());
                }
                self.pop_stack();
                self.pop_stack();
                self.pop_stack();
                self.emit_op(array_store_opcode(&element));
                element
            }
            _ => JType::Int,
        }
    }

    fn emit_inc_dec_value(&mut self, ty: &JType, delta: i32) {
        let bin = if delta < 0 { BinOp::Sub } else { BinOp::Add };
        match ty {
            JType::Long => {
                self.emit_long(1);
                self.emit_binary_opcode_for_type(bin, &JType::Long);
            }
            JType::Float => {
                self.emit_float(1.0f32.to_bits());
                self.emit_binary_opcode_for_type(bin, &JType::Float);
            }
            JType::Double => {
                self.emit_double(1.0f64.to_bits());
                self.emit_binary_opcode_for_type(bin, &JType::Double);
            }
            JType::Byte | JType::Short | JType::Char | JType::Int => {
                self.emit_int(1);
                self.emit_binary_opcode_for_type(bin, &JType::Int);
                if *ty != JType::Int {
                    self.emit_cast_conversion(&JType::Int, ty);
                }
            }
            _ => {
                self.emit_int(delta);
                self.emit_binary_opcode_for_type(bin, ty);
            }
        }
    }

    fn emit_boxed_value_inc(&mut self, wrapper_ty: &JType, delta: i32) {
        let Some(prim) = unboxed_type(wrapper_ty) else {
            return;
        };
        self.convert_stack(wrapper_ty, &prim);
        match prim {
            JType::Byte | JType::Short | JType::Char | JType::Int => {
                self.convert_stack(&prim, &JType::Int);
                self.emit_int(1);
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Int,
                );
                if prim != JType::Int {
                    self.emit_cast_conversion(&JType::Int, &prim);
                }
            }
            JType::Long => {
                self.emit_long(1);
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Long,
                );
            }
            JType::Float => {
                self.emit_float(1.0f32.to_bits());
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Float,
                );
            }
            JType::Double => {
                self.emit_double(1.0f64.to_bits());
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Double,
                );
            }
            _ => {}
        }
        if let JType::Object(wrapper) = wrapper_ty {
            let descriptor = format!("({})L{wrapper};", prim.descriptor());
            let value_of = self.pool.methodref(wrapper, "valueOf", &descriptor);
            self.pop_stack();
            self.emit_u2(0xb8, value_of);
            self.push_stack(VType::Object(wrapper.clone()));
        }
    }

    fn emit_qualified_super_boxed_post_inc(
        &mut self,
        receiver: &Expr,
        accessors: &[crate::program::QualifiedSuperAccessor],
        semantic_ty: &JType,
        delta: i32,
        void_context: bool,
    ) -> JType {
        let get1 = &accessors[0];
        let set = &accessors[1];
        let get2 = &accessors[2];
        self.push_scope();
        let temp_slot = self.allocate_slot(semantic_ty.slots());
        let start = self.code.len() as u32;
        self.declare_local("", semantic_ty.clone(), temp_slot, start);
        // old = get1()
        if get1.has_receiver {
            self.emit_expr(receiver);
        }
        let methodref = self
            .pool
            .methodref(&get1.acc_owner, &get1.name, &get1.descriptor);
        if get1.has_receiver {
            self.pop_stack();
        }
        self.emit_u2(0xb8, methodref);
        self.push_stack(VType::from_jtype(&get1.return_ty));
        if get1.return_ty != *semantic_ty {
            self.convert_stack_line(&get1.return_ty, semantic_ty, Some(receiver.line()));
        }
        self.emit_store(semantic_ty, temp_slot);
        // receiver for setter evaluated before the RHS read
        if set.has_receiver {
            self.emit_expr(receiver);
        }
        if get2.has_receiver {
            self.emit_expr(receiver);
        }
        let methodref = self
            .pool
            .methodref(&get2.acc_owner, &get2.name, &get2.descriptor);
        if get2.has_receiver {
            self.pop_stack();
        }
        self.emit_u2(0xb8, methodref);
        self.push_stack(VType::from_jtype(&get2.return_ty));
        if get2.return_ty != *semantic_ty {
            self.convert_stack_line(&get2.return_ty, semantic_ty, Some(receiver.line()));
        }
        self.emit_boxed_value_inc(semantic_ty, delta);
        let value_param = set
            .params
            .last()
            .cloned()
            .unwrap_or_else(|| set.return_ty.clone());
        if value_param != *semantic_ty && !self.program.is_assignable(semantic_ty, &value_param) {
            self.convert_stack_line(semantic_ty, &value_param, Some(receiver.line()));
        }
        let methodref = self
            .pool
            .methodref(&set.acc_owner, &set.name, &set.descriptor);
        let pop_count = usize::from(set.has_receiver) + 1;
        for _ in 0..pop_count {
            self.pop_stack();
        }
        self.emit_u2(0xb8, methodref);
        self.push_stack(VType::from_jtype(&set.return_ty));
        self.pop_stack();
        if set.return_ty.is_wide() {
            self.emit_op(0x58);
        } else {
            self.emit_op(0x57);
        }
        self.emit_load(semantic_ty, temp_slot);
        if void_context {
            if semantic_ty.is_wide() {
                self.emit_op(0x58);
            } else {
                self.emit_op(0x57);
            }
            self.pop_stack();
        }
        self.pop_scope();
        semantic_ty.clone()
    }

    fn emit_boxed_local_inc_dec(
        &mut self,
        slot: u16,
        ty: &JType,
        delta: i32,
        is_post: bool,
        void_context: bool,
    ) -> JType {
        if is_post {
            let temp_slot = self.allocate_slot(ty.slots());
            self.push_scope();
            let start = self.code.len() as u32;
            self.declare_local("", ty.clone(), temp_slot, start);
            self.emit_load(ty, slot);
            self.emit_store(ty, temp_slot);
            self.emit_load(ty, slot);
            self.emit_boxed_value_inc(ty, delta);
            self.emit_store(ty, slot);
            self.emit_load(ty, temp_slot);
            if void_context {
                self.pop_stack();
                self.emit_op(0x57);
            }
            self.pop_scope();
            return ty.clone();
        }
        self.emit_load(ty, slot);
        self.emit_boxed_value_inc(ty, delta);
        if !void_context {
            self.stack_dup_value(false);
        }
        self.emit_store(ty, slot);
        ty.clone()
    }

    fn is_simple_field_receiver(receiver: &Expr) -> bool {
        matches!(
            receiver,
            Expr::This(_) | Expr::Super(_) | Expr::QualifiedThis(..) | Expr::QualifiedSuper(..)
        )
    }

    fn emit_field_receiver(&mut self, field: &FieldInfo, receiver: Option<&Expr>) -> String {
        let owner = receiver.map_or_else(
            || self.class.internal_name.clone(),
            |recv| self.field_site_owner(recv, field),
        );
        if let Some(recv_expr) = receiver {
            self.emit_expr_typed(recv_expr);
        } else {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
        }
        owner
    }

    fn emit_field_inc_dec(
        &mut self,
        field: &FieldInfo,
        receiver: Option<&Expr>,
        chain: Option<&[String]>,
        delta: i32,
        is_post: bool,
        void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        let is_static = field.flags & ACC_STATIC != 0;
        let owner = if let Some(recv) = receiver {
            self.field_site_owner(recv, field)
        } else if chain.is_some_and(|chain| !chain.is_empty()) {
            field.owner.clone()
        } else {
            self.class.internal_name.clone()
        };
        if is_static
            && chain.is_none()
            && receiver.is_some_and(|recv| self.receiver_class_name(recv).is_none())
        {
            self.emit_expr_void(receiver.unwrap());
        }
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        let semantic_ty = if let Some(recv) = receiver {
            self.semantic_field_type(Some(recv), field)
        } else {
            self.semantic_field_type(None, field)
        };
        let field_vtype = VType::from_jtype(&field.ty);
        let keep_value = !void_context;
        let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
        if boxed {
            let spill = !is_static
                && chain.is_none()
                && receiver.is_some_and(|r| !Self::is_simple_field_receiver(r));
            let recv_ty = receiver.map(|r| self.expr_type(r));
            if spill || is_post {
                self.push_scope();
            }
            let recv_slot = if spill {
                let slot = self.allocate_slot(1);
                let start = self.code.len() as u32;
                let ty = recv_ty
                    .clone()
                    .unwrap_or(JType::Object("java/lang/Object".into()));
                self.declare_local("", ty.clone(), slot, start);
                self.emit_expr_as(receiver.unwrap(), &ty);
                self.emit_store(&ty, slot);
                Some(slot)
            } else {
                None
            };
            let load_receiver = |mg: &mut Self| {
                if let Some(slot) = recv_slot {
                    let ty = recv_ty
                        .clone()
                        .unwrap_or(JType::Object("java/lang/Object".into()));
                    mg.emit_load(&ty, slot);
                } else if let Some(chain) = chain {
                    if chain.is_empty() {
                        mg.emit_op(0x2a);
                        mg.push_stack(mg.current_this_vtype());
                    } else {
                        let _ = mg.emit_load_this_at_chain(chain);
                    }
                } else {
                    let _ = mg.emit_field_receiver(field, receiver);
                }
            };
            if is_post {
                let temp_slot = self.allocate_slot(semantic_ty.slots());
                let start = self.code.len() as u32;
                self.declare_local("", semantic_ty.clone(), temp_slot, start);
                if is_static {
                    self.emit_field_read_semantic(true, index, field, &semantic_ty);
                } else {
                    load_receiver(self);
                    self.pop_stack();
                    self.emit_field_read_semantic(false, index, field, &semantic_ty);
                }
                self.emit_store(&semantic_ty, temp_slot);
                if is_static {
                    self.emit_field_read_semantic(true, index, field, &semantic_ty);
                } else {
                    load_receiver(self);
                    load_receiver(self);
                    self.pop_stack();
                    self.emit_field_read_semantic(false, index, field, &semantic_ty);
                }
                self.emit_boxed_value_inc(&semantic_ty, delta);
                self.emit_u2(if is_static { 0xb3 } else { 0xb5 }, index);
                self.pop_stack();
                if !is_static {
                    self.pop_stack();
                }
                self.emit_load(&semantic_ty, temp_slot);
                if void_context {
                    self.pop_stack();
                    self.emit_op(0x57);
                }
                self.pop_scope();
                return semantic_ty.clone();
            }
            if is_static {
                self.emit_field_read_semantic(true, index, field, &semantic_ty);
            } else {
                load_receiver(self);
                load_receiver(self);
                self.pop_stack();
                self.emit_field_read_semantic(false, index, field, &semantic_ty);
            }
            self.emit_boxed_value_inc(&semantic_ty, delta);
            let preserve = keep_value || spill;
            if preserve {
                if is_static {
                    self.stack_dup_value(false);
                } else {
                    self.stack_dup_x1_value(false);
                }
            }
            self.emit_u2(if is_static { 0xb3 } else { 0xb5 }, index);
            self.pop_stack();
            if !is_static {
                self.pop_stack();
            }
            if preserve && void_context {
                self.pop_stack();
                self.emit_op(0x57);
            }
            if spill || is_post {
                self.pop_scope();
            }
            return semantic_ty.clone();
        }
        let old_keep = is_post && keep_value;
        if is_static {
            self.emit_u2(0xb2, index);
            self.push_stack(field_vtype.clone());
            if old_keep {
                self.stack_dup_value(field.ty.is_wide());
            }
            let bin = if delta < 0 { BinOp::Sub } else { BinOp::Add };
            match field.ty {
                JType::Long => {
                    self.emit_long(1);
                    self.emit_binary_opcode_for_type(bin, &JType::Long);
                }
                JType::Float => {
                    self.emit_float(1.0f32.to_bits());
                    self.emit_binary_opcode_for_type(bin, &JType::Float);
                }
                JType::Double => {
                    self.emit_double(1.0f64.to_bits());
                    self.emit_binary_opcode_for_type(bin, &JType::Double);
                }
                JType::Byte | JType::Short | JType::Char => {
                    self.emit_int(1);
                    self.emit_binary_opcode_for_type(bin, &JType::Int);
                    self.emit_cast_conversion(&JType::Int, &field.ty);
                }
                _ => {
                    self.emit_int(1);
                    self.emit_binary_opcode_for_type(bin, &JType::Int);
                }
            }
            if !is_post && keep_value {
                self.stack_dup_value(field.ty.is_wide());
            }
            self.emit_u2(0xb3, index);
            self.pop_stack();
            return field.ty.clone();
        }
        if let Some(chain) = chain {
            if chain.is_empty() {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
            } else {
                let _ = self.emit_load_this_at_chain(chain);
            }
        } else {
            let _ = self.emit_field_receiver(field, receiver);
        }
        self.stack_dup_value(false);
        self.pop_stack();
        self.emit_u2(0xb4, index);
        self.push_stack(field_vtype.clone());
        if old_keep {
            self.stack_dup_x1_value(field.ty.is_wide());
        }
        let bin = if delta < 0 { BinOp::Sub } else { BinOp::Add };
        match field.ty {
            JType::Long => {
                self.emit_long(1);
                self.emit_binary_opcode_for_type(bin, &JType::Long);
            }
            JType::Float => {
                self.emit_float(1.0f32.to_bits());
                self.emit_binary_opcode_for_type(bin, &JType::Float);
            }
            JType::Double => {
                self.emit_double(1.0f64.to_bits());
                self.emit_binary_opcode_for_type(bin, &JType::Double);
            }
            JType::Byte | JType::Short | JType::Char => {
                self.emit_int(1);
                self.emit_binary_opcode_for_type(bin, &JType::Int);
                self.emit_cast_conversion(&JType::Int, &field.ty);
            }
            _ => {
                self.emit_int(1);
                self.emit_binary_opcode_for_type(bin, &JType::Int);
            }
        }
        if !is_post && keep_value {
            self.stack_dup_x1_value(field.ty.is_wide());
        }
        self.emit_u2(0xb5, index);
        self.pop_stack();
        self.pop_stack();
        field.ty.clone()
    }

    fn emit_compound_operation(&mut self, op: AssignOp, lhs_ty: &JType, rhs: &Expr) -> JType {
        let bin = assign_to_binop(op);
        if matches!(bin, BinOp::Shl | BinOp::Shr | BinOp::Ushr) {
            let lhs_prim = if lhs_ty.is_reference() {
                unboxed_type(lhs_ty).unwrap_or_else(|| lhs_ty.clone())
            } else {
                lhs_ty.clone()
            };
            let operand_ty = if lhs_prim == JType::Long {
                JType::Long
            } else {
                JType::Int
            };
            if lhs_ty != &operand_ty {
                self.convert_stack(lhs_ty, &operand_ty);
            }
            self.emit_expr_as(rhs, &JType::Int);
            self.pop_stack();
            self.pop_stack();
            let opcode = match (bin, &operand_ty) {
                (BinOp::Shl, JType::Long) => 0x79,
                (BinOp::Shr, JType::Long) => 0x7b,
                (BinOp::Ushr, JType::Long) => 0x7d,
                (BinOp::Shl, _) => 0x78,
                (BinOp::Shr, _) => 0x7a,
                (BinOp::Ushr, _) => 0x7c,
                _ => 0x78,
            };
            self.emit_op(opcode);
            self.push_stack(VType::from_jtype(&operand_ty));
            if lhs_ty != &operand_ty {
                self.emit_cast_conversion(&operand_ty, lhs_ty);
            }
            return lhs_ty.clone();
        }
        let lhs_prim = if lhs_ty.is_reference() {
            unboxed_type(lhs_ty).unwrap_or_else(|| lhs_ty.clone())
        } else {
            lhs_ty.clone()
        };
        let rhs_ty = self.expr_type(rhs);
        let rhs_prim = if rhs_ty.is_reference() {
            unboxed_type(&rhs_ty).unwrap_or(rhs_ty.clone())
        } else {
            rhs_ty.clone()
        };
        let operand_ty = if lhs_prim == JType::Boolean && rhs_prim == JType::Boolean {
            JType::Int
        } else {
            numeric_promote(&lhs_prim, &rhs_prim)
        };
        if lhs_ty != &operand_ty {
            self.convert_stack(lhs_ty, &operand_ty);
        }
        self.emit_expr_as(rhs, &operand_ty);
        self.emit_binary_opcode_for_type(bin, &operand_ty);
        if lhs_ty != &operand_ty {
            self.emit_cast_conversion(&operand_ty, lhs_ty);
        }
        lhs_ty.clone()
    }

    fn stack_dup_value(&mut self, wide: bool) {
        let top = self.stack.last().cloned().unwrap_or(VType::Top);
        self.emit_op(if wide { 0x5c } else { 0x59 });
        self.push_stack(top);
    }

    fn stack_dup_x1_value(&mut self, wide: bool) {
        let value = self.pop_stack();
        let receiver = self.pop_stack();
        self.emit_op(if wide { 0x5d } else { 0x5a });
        self.push_stack(value.clone());
        self.push_stack(receiver);
        self.push_stack(value);
    }

    fn stack_dup_array_value(&mut self, wide: bool) {
        let value = self.pop_stack();
        let index = self.pop_stack();
        let array = self.pop_stack();
        self.emit_op(if wide { 0x5e } else { 0x5b });
        self.push_stack(value.clone());
        self.push_stack(array);
        self.push_stack(index);
        self.push_stack(value);
    }

    fn emit_binary_opcode_for_type(&mut self, op: BinOp, ty: &JType) {
        let promoted = if ty.is_int_like() {
            JType::Int
        } else {
            ty.clone()
        };
        self.pop_stack();
        self.pop_stack();
        let opcode = binary_opcode(op, &promoted);
        self.emit_op(opcode);
        self.push_stack(VType::from_jtype(&promoted));
    }

    fn emit_assignment(
        &mut self,
        op: AssignOp,
        lhs: &Expr,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        match lhs {
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    if op == AssignOp::Assign {
                        if void_context {
                            self.emit_expr_as(rhs, &ty);
                            self.emit_store(&ty, slot);
                        } else {
                            self.emit_expr_as(rhs, &ty);
                            self.stack_dup_value(ty.is_wide());
                            self.emit_store(&ty, slot);
                        }
                        return ty;
                    }
                    if op == AssignOp::AddAssign
                        && (is_string(&ty) || is_string(&self.expr_type(rhs)))
                    {
                        self.emit_load(&ty, slot);
                        self.emit_string_concat_with_lhs(lhs, rhs, &ty);
                        if !void_context {
                            self.stack_dup_value(false);
                        }
                        self.emit_store(&ty, slot);
                        return ty;
                    }
                    if let Expr::IntLit(value, _) = rhs
                        && ty == JType::Int
                        && op != AssignOp::Assign
                    {
                        // javac uses iinc/iinc_w only for int +=/-= constant.
                        if matches!(op, AssignOp::AddAssign | AssignOp::SubAssign) {
                            let delta = if op == AssignOp::AddAssign {
                                *value
                            } else {
                                value.wrapping_neg()
                            };
                            if (-32768..=32767).contains(&delta)
                                && (slot > 255 || !(-128..=127).contains(&delta))
                            {
                                if !void_context {
                                    self.emit_load(&ty, slot);
                                }
                                self.emit_op(0xc4);
                                self.flush_line();
                                self.code.push(0x84);
                                self.code.extend_from_slice(&slot.to_be_bytes());
                                self.code.extend_from_slice(&(delta as i16).to_be_bytes());
                                if !void_context {
                                    self.emit_load(&ty, slot);
                                }
                                return ty;
                            }
                            if (-128..=127).contains(&delta) {
                                if !void_context {
                                    self.emit_load(&ty, slot);
                                }
                                self.emit_u1(0x84, slot as u8);
                                self.code.push(delta as i8 as u8);
                                if !void_context {
                                    self.emit_load(&ty, slot);
                                }
                                return ty;
                            }
                        }
                    }
                    self.emit_load(&ty, slot);
                    self.emit_compound_operation(op, &ty, rhs);
                    if void_context {
                        self.emit_store(&ty, slot);
                    } else {
                        self.stack_dup_value(ty.is_wide());
                        self.emit_store(&ty, slot);
                    }
                    return ty;
                }
                if let Some((field, chain)) = self.lookup_field_chain(name) {
                    let owner = if chain.is_empty() {
                        self.class.internal_name.clone()
                    } else {
                        field.owner.clone()
                    };
                    let semantic_ty = if chain.is_empty() {
                        self.semantic_field_type(None, &field)
                    } else {
                        self.semantic_field_type(Some(&Expr::This(0)), &field)
                    };
                    if op == AssignOp::AddAssign
                        && (is_string(&semantic_ty) || is_string(&self.expr_type(rhs)))
                    {
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        if field.flags & ACC_STATIC != 0 {
                            self.emit_u2(0xb2, index);
                            self.push_stack(VType::from_jtype(&field.ty));
                            self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                            if !void_context {
                                self.stack_dup_value(false);
                            }
                            self.emit_u2(0xb3, index);
                            self.pop_stack();
                        } else {
                            let reload = self.expr_assigns_same_field(rhs, &field);
                            if chain.is_empty() {
                                self.emit_op(0x2a);
                                self.push_stack(self.current_this_vtype());
                                if reload {
                                    self.emit_op(0x2a);
                                    self.push_stack(self.current_this_vtype());
                                } else {
                                    self.stack_dup_value(false);
                                }
                            } else {
                                let _ = self.emit_load_this_at_chain(&chain);
                                if reload {
                                    let _ = self.emit_load_this_at_chain(&chain);
                                } else {
                                    self.stack_dup_value(false);
                                }
                            }
                            self.pop_stack();
                            self.emit_u2(0xb4, index);
                            self.push_stack(VType::from_jtype(&field.ty));
                            self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                            if !void_context {
                                self.stack_dup_x1_value(false);
                            }
                            self.emit_u2(0xb5, index);
                            self.pop_stack();
                            self.pop_stack();
                        }
                        return semantic_ty;
                    }
                    return self.emit_field_assignment_chain(
                        field,
                        owner,
                        &chain,
                        op,
                        rhs,
                        void_context,
                    );
                }
                JType::Int
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                if op == AssignOp::Assign {
                    self.emit_expr(array);
                    self.emit_expr_as(index, &JType::Int);
                    self.emit_expr_as(rhs, &element);
                    if !void_context {
                        self.stack_dup_array_value(element.is_wide());
                    }
                    for _ in 0..3 {
                        self.pop_stack();
                    }
                    self.emit_op(array_store_opcode(&element));
                    return element;
                }
                if element.is_reference() && unboxed_type(&element).is_some() {
                    self.push_scope();
                    let array_slot = self.allocate_slot(1);
                    let start = self.code.len() as u32;
                    self.declare_local("", array_ty.clone(), array_slot, start);
                    self.emit_expr(array);
                    self.emit_store(&array_ty, array_slot);
                    let index_const = self.eval_const_int(index).is_some();
                    let index_slot = if index_const {
                        None
                    } else {
                        let slot = self.allocate_slot(1);
                        let start = self.code.len() as u32;
                        self.declare_local("", JType::Int, slot, start);
                        self.emit_expr_as(index, &JType::Int);
                        self.emit_store(&JType::Int, slot);
                        Some(slot)
                    };
                    self.emit_load(&array_ty, array_slot);
                    if let Some(slot) = index_slot {
                        self.emit_load(&JType::Int, slot);
                    } else {
                        self.emit_expr_as(index, &JType::Int);
                    }
                    self.emit_load(&array_ty, array_slot);
                    if let Some(slot) = index_slot {
                        self.emit_load(&JType::Int, slot);
                    } else {
                        self.emit_expr_as(index, &JType::Int);
                    }
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_load_opcode(&element));
                    self.push_stack(VType::from_jtype(&element));
                    self.emit_compound_operation(op, &element, rhs);
                    self.stack_dup_array_value(false);
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_store_opcode(&element));
                    if void_context {
                        self.pop_stack();
                        self.emit_op(0x57);
                    }
                    self.pop_scope();
                    return element;
                }
                self.emit_expr(array);
                self.emit_expr_as(index, &JType::Int);
                self.emit_op(0x5c);
                let idx_v = self.stack.last().cloned().unwrap_or(VType::Top);
                let arr_v = self
                    .stack
                    .get(self.stack.len().saturating_sub(2))
                    .cloned()
                    .unwrap_or(VType::Top);
                self.push_stack(arr_v);
                self.push_stack(idx_v);
                self.emit_op(array_load_opcode(&element));
                self.pop_stack();
                self.pop_stack();
                self.push_stack(VType::from_jtype(&element));
                self.emit_compound_operation(op, &element, rhs);
                if !void_context {
                    self.stack_dup_array_value(element.is_wide());
                }
                self.pop_stack();
                self.pop_stack();
                self.pop_stack();
                self.emit_op(array_store_opcode(&element));
                element
            }
            Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } => {
                if let Expr::QualifiedSuper(target_name, _) = receiver.as_ref()
                    && self.qualified_super_parts(target_name).is_some()
                {
                    if let Some(accessor) = self
                        .program
                        .qualified_super_accessors
                        .get(site_id)
                        .and_then(|list| list.first())
                        .cloned()
                    {
                        if accessor.has_receiver {
                            self.emit_expr(receiver);
                        } else {
                            self.emit_expr(receiver);
                            self.pop_stack();
                            self.emit_op(0x57);
                        }
                        let param_index = usize::from(accessor.has_receiver);
                        if let Some(extra_ty) = accessor.params.get(param_index) {
                            self.emit_expr_as(rhs, extra_ty);
                        } else {
                            self.emit_expr(rhs);
                        }
                        let methodref = self.pool.methodref(
                            &accessor.acc_owner,
                            &accessor.name,
                            &accessor.descriptor,
                        );
                        for _ in 0..(param_index + 1) {
                            self.pop_stack();
                        }
                        self.emit_u2(0xb8, methodref);
                        if accessor.return_ty != JType::Void {
                            self.push_stack(VType::from_jtype(&accessor.return_ty));
                        }
                        if void_context && accessor.return_ty != JType::Void {
                            if accessor.return_ty.is_wide() {
                                self.emit_op(0x58);
                            } else {
                                self.emit_op(0x57);
                            }
                            self.pop_stack();
                        }
                        return accessor.return_ty;
                    }
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let owner = self.field_site_owner(receiver, &field);
                    let semantic_ty = self.semantic_field_type(Some(receiver), &field);
                    if op == AssignOp::AddAssign
                        && (is_string(&semantic_ty) || is_string(&self.expr_type(rhs)))
                    {
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        if field.flags & ACC_STATIC != 0 {
                            if self.receiver_class_name(receiver).is_none() {
                                self.emit_expr_void(receiver);
                            }
                            self.emit_field_read_semantic(true, index, &field, &semantic_ty);
                            self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                            if !void_context {
                                self.stack_dup_value(false);
                            }
                            self.emit_u2(0xb3, index);
                            self.pop_stack();
                        } else {
                            let reload = self.expr_assigns_same_field(rhs, &field);
                            self.emit_expr_typed(receiver);
                            if reload {
                                self.emit_expr_typed(receiver);
                            } else {
                                self.stack_dup_value(false);
                            }
                            self.pop_stack();
                            self.emit_u2(0xb4, index);
                            self.push_stack(VType::from_jtype(&field.ty));
                            self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                            if !void_context {
                                self.stack_dup_x1_value(false);
                            }
                            self.emit_u2(0xb5, index);
                            self.pop_stack();
                            self.pop_stack();
                        }
                        return semantic_ty;
                    }
                    if field.flags & ACC_STATIC != 0 {
                        if self.receiver_class_name(receiver).is_none() {
                            self.emit_expr_void(receiver);
                        }
                        return self.emit_field_assignment(field, owner, op, rhs, void_context);
                    }
                    if op == AssignOp::Assign {
                        let descriptor = field.ty.descriptor();
                        self.emit_expr_typed(receiver);
                        self.emit_expr_as(rhs, &semantic_ty);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        if !void_context {
                            self.stack_dup_x1_value(semantic_ty.is_wide());
                        }
                        self.emit_u2(0xb5, index);
                        self.pop_stack();
                        self.pop_stack();
                        return semantic_ty;
                    }
                    // Compound field assignment: receiver.field op= rhs
                    let receiver_ty = self.expr_type(receiver);
                    let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
                    let spill_receiver = boxed && !Self::is_simple_field_receiver(receiver);
                    let reload = boxed || self.expr_assigns_same_field(rhs, &field);
                    let recv_slot = if spill_receiver {
                        self.push_scope();
                        let slot = self.allocate_slot(receiver_ty.slots());
                        let start = self.code.len() as u32;
                        self.declare_local("", receiver_ty.clone(), slot, start);
                        self.emit_expr_as(receiver, &receiver_ty);
                        self.emit_store(&receiver_ty, slot);
                        Some(slot)
                    } else {
                        None
                    };
                    if let Some(slot) = recv_slot {
                        self.emit_load(&receiver_ty, slot);
                        self.emit_load(&receiver_ty, slot);
                    } else {
                        self.emit_expr_typed(receiver);
                        if reload {
                            self.emit_expr_typed(receiver);
                        } else {
                            self.stack_dup_value(false);
                        }
                    }
                    self.pop_stack();
                    let descriptor = field.ty.descriptor();
                    let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                    self.emit_field_read_semantic(false, index, &field, &semantic_ty);
                    self.emit_compound_operation(op, &semantic_ty, rhs);
                    if !void_context || recv_slot.is_some() {
                        self.stack_dup_x1_value(semantic_ty.is_wide());
                    }
                    self.emit_u2(0xb5, index);
                    self.pop_stack();
                    self.pop_stack();
                    if void_context && recv_slot.is_some() {
                        self.pop_stack();
                        self.emit_op(if semantic_ty.is_wide() { 0x58 } else { 0x57 });
                    }
                    if recv_slot.is_some() {
                        self.pop_scope();
                    }
                    return semantic_ty;
                }
                JType::Int
            }
            _ => JType::Int,
        }
    }

    fn expr_assigns_same_field(&self, expr: &Expr, field: &FieldInfo) -> bool {
        let same_lhs = |lhs: &Expr| -> bool {
            match lhs {
                Expr::Name(name, _) => {
                    if self.active_local(name).is_some() {
                        false
                    } else {
                        self.lookup_field_chain(name)
                            .is_some_and(|(f, _)| f.name == field.name && f.owner == field.owner)
                    }
                }
                Expr::Field { receiver, name, .. } => self
                    .resolve_field_expr(receiver, name)
                    .is_some_and(|f| f.name == field.name && f.owner == field.owner),
                _ => false,
            }
        };
        let walk = |expr: &Expr| -> bool { self.expr_assigns_same_field(expr, field) };
        match expr {
            Expr::Assign { lhs, rhs, .. } => same_lhs(lhs) || walk(lhs) || walk(rhs),
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => walk(expr),
            Expr::Binary { lhs, rhs, .. } => walk(lhs) || walk(rhs),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => walk(cond) || walk(then_expr) || walk(else_expr),
            Expr::Call { callee, args, .. } => walk(callee) || args.iter().any(walk),
            Expr::Field { receiver, .. } => walk(receiver),
            Expr::New { receiver, args, .. } => {
                receiver.as_deref().is_some_and(walk) || args.iter().any(walk)
            }
            Expr::NewArray { dims, init, .. } => {
                dims.iter().flatten().any(walk)
                    || init.as_ref().is_some_and(|items| items.iter().any(walk))
            }
            Expr::ArrayAccess { array, index, .. } => walk(array) || walk(index),
            Expr::ArrayInit { elements, .. } => elements.iter().any(walk),
            Expr::Instanceof { value, .. } => walk(value),
            _ => false,
        }
    }

    fn emit_field_assignment_chain(
        &mut self,
        field: FieldInfo,
        owner: String,
        chain: &[String],
        op: AssignOp,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        if chain.is_empty() {
            return self.emit_field_assignment(field, owner, op, rhs, void_context);
        }
        let descriptor = field.ty.descriptor();
        if field.flags & ACC_STATIC != 0 {
            return self.emit_field_assignment(field, owner, op, rhs, void_context);
        }
        let semantic_ty = self.semantic_field_type(Some(&Expr::This(0)), &field);
        if op == AssignOp::Assign {
            let _ = self.emit_load_this_at_chain(chain);
            self.emit_expr_as(rhs, &semantic_ty);
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            if !void_context {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
        } else {
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
            let reload = boxed || self.expr_assigns_same_field(rhs, &field);
            let _ = self.emit_load_this_at_chain(chain);
            if reload {
                let _ = self.emit_load_this_at_chain(chain);
            } else {
                self.stack_dup_value(false);
            }
            self.pop_stack();
            self.emit_field_read_semantic(false, index, &field, &semantic_ty);
            self.emit_compound_operation(op, &semantic_ty, rhs);
            if !void_context {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
        }
        semantic_ty
    }

    fn emit_field_assignment(
        &mut self,
        field: FieldInfo,
        owner: String,
        op: AssignOp,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        let semantic_ty = self.semantic_field_type(None, &field);
        if field.flags & ACC_STATIC != 0 {
            if op == AssignOp::Assign {
                self.emit_expr_as(rhs, &semantic_ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                if !void_context {
                    self.stack_dup_value(semantic_ty.is_wide());
                }
                self.emit_u2(0xb3, index);
                self.pop_stack();
            } else {
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.emit_field_read_semantic(true, index, &field, &semantic_ty);
                self.emit_compound_operation(op, &semantic_ty, rhs);
                if !void_context {
                    self.stack_dup_value(semantic_ty.is_wide());
                }
                self.emit_u2(0xb3, index);
                self.pop_stack();
            }
            return semantic_ty;
        }
        // Instance field via implicit this (Name expression).
        if op == AssignOp::Assign {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            self.emit_expr_as(rhs, &semantic_ty);
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            if !void_context {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
        } else {
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
            let reload = boxed || self.expr_assigns_same_field(rhs, &field);
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            if reload {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
            } else {
                self.stack_dup_value(false);
            }
            self.pop_stack();
            self.emit_field_read_semantic(false, index, &field, &semantic_ty);
            self.emit_compound_operation(op, &semantic_ty, rhs);
            if !void_context {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
        }
        semantic_ty
    }

    fn signature_polymorphic_target(
        &self,
        callee: &Expr,
        _args: &[Expr],
    ) -> Option<(String, String)> {
        let Expr::Field { receiver, name, .. } = callee else {
            return None;
        };
        let owner = self.expr_type(receiver).class_name()?.to_string();
        let method_handle = "java/lang/invoke/MethodHandle";
        let var_handle = "java/lang/invoke/VarHandle";
        let base = if owner == method_handle
            || self.program.is_assignable(
                &JType::Object(owner.clone()),
                &JType::Object(method_handle.into()),
            ) {
            method_handle
        } else if owner == var_handle
            || self.program.is_assignable(
                &JType::Object(owner.clone()),
                &JType::Object(var_handle.into()),
            )
        {
            var_handle
        } else {
            return None;
        };
        if base == method_handle && name == "invokeWithArguments" {
            return None;
        }
        let is_poly = crate::jdk_lookup::methods_named(base, name)
            .any(|sig| sig.is_varargs && !sig.is_static && sig.params == "[Ljava/lang/Object;");
        if !is_poly {
            return None;
        }
        Some((base.to_string(), name.clone()))
    }

    fn emit_sigpoly_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        line: u32,
        owner: &str,
        name: &str,
        return_ty: &JType,
    ) -> JType {
        let Expr::Field { receiver, .. } = callee else {
            return JType::Object("java/lang/Object".into());
        };
        self.emit_expr(receiver);
        let mut arg_types = Vec::with_capacity(args.len());
        for arg in args {
            let ty = if matches!(arg, Expr::NullLit(_)) {
                JType::Object("java/lang/Void".into())
            } else {
                self.expr_type(arg)
            };
            self.emit_expr(arg);
            arg_types.push(ty);
        }
        let mut descriptor = String::from("(");
        for ty in &arg_types {
            descriptor.push_str(&ty.descriptor());
        }
        descriptor.push(')');
        descriptor.push_str(&return_ty.descriptor());
        let methodref = self.pool.methodref(owner, name, &descriptor);
        for _ in 0..=args.len() {
            self.pop_stack();
        }
        self.set_line(line);
        self.emit_u2(0xb6, methodref);
        if *return_ty != JType::Void {
            self.push_stack(VType::from_jtype(return_ty));
        }
        return_ty.clone()
    }

    fn emit_call(&mut self, callee: &Expr, args: &[Expr], line: u32) -> JType {
        self.emit_call_ctx(callee, args, line, None)
    }

    fn emit_call_ctx(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        line: u32,
        return_override: Option<JType>,
    ) -> JType {
        if let Some((owner, name)) = self.signature_polymorphic_target(callee, args) {
            let return_ty =
                return_override.unwrap_or_else(|| JType::Object("java/lang/Object".into()));
            return self.emit_sigpoly_call(callee, args, line, &owner, &name, &return_ty);
        }
        // Constructor chaining super(...)/this(...) is handled in constructors;
        // if encountered elsewhere, compile as a no-op void call.
        if let Expr::Super(_) | Expr::This(_) = callee {
            return JType::Void;
        }
        if let Expr::Field {
            receiver,
            name,
            site_id,
            ..
        } = callee
            && let Expr::QualifiedSuper(target_name, _) = receiver.as_ref()
            && let Some((_, lookup)) = self.qualified_super_parts(target_name)
        {
            let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
            let info = self
                .program
                .resolve_method(&lookup, name, &arg_types)
                .or_else(|| external_method_info(self.program, &lookup, name, &arg_types, false));
            if let Some(info) = info {
                if let Some(accessor) = self
                    .program
                    .qualified_super_accessors
                    .get(site_id)
                    .and_then(|list| list.first())
                    .cloned()
                {
                    if accessor.has_receiver {
                        self.emit_expr(receiver);
                    } else {
                        self.emit_expr(receiver);
                        self.pop_stack();
                        self.emit_op(0x57);
                    }
                    self.emit_arguments(args, Some(&info.params));
                    self.set_line(line);
                    let methodref = self.pool.methodref(
                        &accessor.acc_owner,
                        &accessor.name,
                        &accessor.descriptor,
                    );
                    let pop_count = args.len() + usize::from(accessor.has_receiver);
                    for _ in 0..pop_count {
                        self.pop_stack();
                    }
                    self.emit_u2(0xb8, methodref);
                    if accessor.return_ty != JType::Void {
                        self.push_stack(VType::from_jtype(&accessor.return_ty));
                    }
                    return accessor.return_ty;
                }
            }
        }
        if let Some((info, kind)) = self.resolve_call(callee, args) {
            let pack_varargs = info.flags & crate::model::ACC_VARARGS != 0
                && !info.params.is_empty()
                && (args.len() != info.params.len()
                    || !args.last().is_some_and(|last| {
                        self.program
                            .is_assignable(&self.expr_type(last), info.params.last().unwrap())
                    }));
            match callee {
                Expr::Name(..) => {
                    if kind != CallKind::Static {
                        let outer_owner = info.owner != self.class.internal_name
                            && self.is_enclosing_class(&info.owner);
                        if outer_owner && self.emit_enclosing_instance(&info.owner) {
                            // Receiver already loaded from enclosing instance chain.
                        } else {
                            self.emit_op(0x2a);
                            self.push_stack(self.current_this_vtype());
                        }
                    }
                }
                Expr::Field { receiver, .. } if kind != CallKind::Static => {
                    let receiver_semantic = self.expr_type(receiver);
                    self.emit_expr_typed(receiver);
                    if let JType::Object(owner_name) = JType::Object(info.owner.clone()) {
                        if receiver_semantic != JType::Object(owner_name.clone())
                            && receiver_semantic.is_reference()
                            && !self
                                .program
                                .is_assignable(&receiver_semantic, &JType::Object(owner_name))
                        {
                            self.convert_stack_line(
                                &receiver_semantic,
                                &JType::Object(info.owner.clone()),
                                Some(line),
                            );
                        }
                    }
                }
                Expr::Field { receiver, .. } if self.receiver_class_name(receiver).is_none() => {
                    self.emit_expr_void(receiver);
                }
                _ => {}
            }
            let explicit_type_args: &[JType] = match callee {
                Expr::Field { type_args, .. } => type_args,
                _ => &[],
            };
            let expected = self.expected_gtype.take();
            let generic = self.compute_call_generic_cached(callee, args, &info, expected.as_ref());
            let generic_element = generic.param_gtypes.last().and_then(|param| match param {
                GType::Array(element) => Some(element.erase(&generic.bounds)),
                _ => None,
            });
            {
                let call_params: Vec<JType> = generic
                    .param_gtypes
                    .iter()
                    .map(|param| param.erase(&generic.bounds))
                    .collect();
                let params_for_args = if call_params.len() == info.params.len() {
                    Some(call_params.as_slice())
                } else {
                    Some(info.params.as_slice())
                };
                self.emit_invocation_args(
                    args,
                    params_for_args,
                    pack_varargs,
                    info.varargs_generic,
                    explicit_type_args,
                    generic_element,
                );
            }
            let owner = self.call_site_owner(callee, &info);
            let interface_owner = self
                .program
                .class_by_internal(&owner)
                .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
                || crate::jdk_lookup::is_interface(&owner);
            let pop_count = if pack_varargs {
                info.params.len().max(1) + usize::from(kind != CallKind::Static)
            } else {
                args.len() + usize::from(kind != CallKind::Static)
            };
            self.set_line(line);
            if interface_owner && kind == CallKind::Virtual {
                let methodref = self
                    .pool
                    .interface_methodref(&owner, &info.name, &info.descriptor);
                for _ in 0..pop_count {
                    self.pop_stack();
                }
                self.emit_u2(0xb9, methodref);
                let count = 1u16
                    + info
                        .params
                        .iter()
                        .map(crate::model::JType::slots)
                        .sum::<u16>();
                self.code.push(count as u8);
                self.code.push(0);
            } else if interface_owner {
                let methodref = self
                    .pool
                    .interface_methodref(&owner, &info.name, &info.descriptor);
                for _ in 0..pop_count {
                    self.pop_stack();
                }
                let opcode = match kind {
                    CallKind::Static => 0xb8,
                    CallKind::Special => 0xb7,
                    CallKind::Virtual => unreachable!(),
                };
                self.emit_u2(opcode, methodref);
            } else {
                let methodref = self.pool.methodref(&owner, &info.name, &info.descriptor);
                for _ in 0..pop_count {
                    self.pop_stack();
                }
                let opcode = match kind {
                    CallKind::Static => 0xb8,
                    CallKind::Special => 0xb7,
                    CallKind::Virtual => 0xb6,
                };
                self.emit_u2(opcode, methodref);
            }
            if info.name == "clone"
                && info.descriptor == "()Ljava/lang/Object;"
                && matches!(info.return_ty, JType::Array(_))
            {
                let class_index = self.pool.class(&info.return_ty.descriptor());
                self.emit_u2(0xc0, class_index);
            }
            let result_ty = info.return_ty.clone();
            if result_ty != JType::Void {
                self.push_stack(VType::from_jtype(&result_ty));
            }
            result_ty
        } else {
            // Unknown method: emit arguments as side effects and return void.
            for arg in args {
                self.emit_expr_void(arg);
            }
            JType::Void
        }
    }

    fn emit_cast_conversion(&mut self, from: &JType, to: &JType) {
        if from == to {
            return;
        }
        if from.is_int_like() && to.is_int_like() {
            let opcode = match to {
                JType::Byte => Some(0x91),
                JType::Char => Some(0x92),
                JType::Short => Some(0x93),
                _ => None,
            };
            if let Some(opcode) = opcode {
                self.emit_op(opcode);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        if from.is_int_like() && matches!(to, JType::Long | JType::Float | JType::Double) {
            self.convert_stack(from, to);
            return;
        }
        if matches!(
            from,
            JType::Boolean
                | JType::Byte
                | JType::Short
                | JType::Char
                | JType::Int
                | JType::Long
                | JType::Float
                | JType::Double
        ) && to.is_reference()
        {
            self.convert_stack(from, to);
            return;
        }
        if to.is_int_like() && matches!(from, JType::Long | JType::Float | JType::Double) {
            let opcode = match from {
                JType::Long => 0x88,
                JType::Float => 0x8b,
                JType::Double => 0x8e,
                _ => return,
            };
            self.emit_op(opcode);
            self.pop_stack();
            self.push_stack(VType::Int);
            if matches!(to, JType::Byte | JType::Char | JType::Short) {
                let opcode = match to {
                    JType::Byte => 0x91,
                    JType::Char => 0x92,
                    JType::Short => 0x93,
                    _ => 0,
                };
                self.emit_op(opcode);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        if matches!(from, JType::Long | JType::Float | JType::Double)
            && matches!(to, JType::Long | JType::Float | JType::Double)
        {
            self.convert_stack(from, to);
            return;
        }
        if !to.is_reference() && from.is_reference() && *to != JType::Void {
            if let JType::Object(source_name) = from
                && let Some(source_prim) = unboxed_type(from)
            {
                let (method, descriptor) = match source_prim {
                    JType::Boolean => ("booleanValue", "()Z"),
                    JType::Byte => ("byteValue", "()B"),
                    JType::Short => ("shortValue", "()S"),
                    JType::Char => ("charValue", "()C"),
                    JType::Int => ("intValue", "()I"),
                    JType::Long => ("longValue", "()J"),
                    JType::Float => ("floatValue", "()F"),
                    JType::Double => ("doubleValue", "()D"),
                    _ => return,
                };
                let methodref = self.pool.methodref(source_name, method, descriptor);
                self.pop_stack();
                self.emit_u2(0xb6, methodref);
                self.push_stack(VType::from_jtype(&source_prim));
                if source_prim != *to {
                    self.convert_stack(&source_prim, to);
                }
                return;
            }
            let wrapper = match to {
                JType::Boolean => "java/lang/Boolean",
                JType::Byte => "java/lang/Byte",
                JType::Short => "java/lang/Short",
                JType::Char => "java/lang/Character",
                JType::Int => "java/lang/Integer",
                JType::Long => "java/lang/Long",
                JType::Float => "java/lang/Float",
                JType::Double => "java/lang/Double",
                _ => return,
            };
            let primitive = match to {
                JType::Boolean => JType::Boolean,
                JType::Byte => JType::Byte,
                JType::Short => JType::Short,
                JType::Char => JType::Char,
                JType::Int => JType::Int,
                JType::Long => JType::Long,
                JType::Float => JType::Float,
                JType::Double => JType::Double,
                _ => return,
            };
            let (method, descriptor) = match to {
                JType::Boolean => ("booleanValue", "()Z"),
                JType::Byte => ("byteValue", "()B"),
                JType::Short => ("shortValue", "()S"),
                JType::Char => ("charValue", "()C"),
                JType::Int => ("intValue", "()I"),
                JType::Long => ("longValue", "()J"),
                JType::Float => ("floatValue", "()F"),
                JType::Double => ("doubleValue", "()D"),
                _ => return,
            };
            let class_index = self.pool.class(wrapper);
            self.emit_u2(0xc0, class_index); // checkcast before unboxing
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Object(wrapper.to_string());
            }
            let methodref = self.pool.methodref(wrapper, method, descriptor);
            self.pop_stack();
            self.emit_u2(0xb6, methodref);
            self.push_stack(VType::from_jtype(&primitive));
            if primitive != *to {
                self.convert_stack(&primitive, to);
            }
            return;
        }
        if to.is_reference() && from.is_reference() && from != to {
            if self.program.is_assignable(from, to) {
                return;
            }
            let target_descriptor = to.descriptor();
            let target_name = match to {
                JType::Object(name) => name.as_str(),
                _ => target_descriptor.as_str(),
            };
            let class_index = self.pool.class(target_name);
            self.emit_u2(0xc0, class_index); // checkcast
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
        }
    }

    // ------------------------------------------------------------------
    // Conditions
    // ------------------------------------------------------------------

    fn emit_cond_false(&mut self, expr: &Expr, target: usize) {
        if let Some(value) = self.eval_const_int(expr) {
            if value == 0 {
                self.emit_goto(target);
            }
            return;
        }
        match expr {
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let then_const = self.eval_const_int(then_expr);
                let else_const = self.eval_const_int(else_expr);
                match (then_const, else_const) {
                    (Some(0), Some(0)) => {
                        self.emit_goto(target);
                    }
                    (Some(0), Some(_)) => {
                        self.emit_cond_true(cond, target);
                    }
                    (Some(_), Some(0)) => {
                        self.emit_cond_false(cond, target);
                    }
                    (Some(_), Some(_)) => {}
                    (None, Some(0)) => {
                        self.emit_cond_false(cond, target);
                        if self.reachable {
                            self.emit_cond_false(then_expr, target);
                        }
                    }
                    (Some(0), None) => {
                        self.emit_cond_true(cond, target);
                        if self.reachable {
                            self.emit_cond_false(else_expr, target);
                        }
                    }
                    (Some(_), None) => {
                        let eval_else = self.new_label();
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, eval_else);
                        if self.reachable {
                            self.emit_goto(end_label);
                        }
                        self.place_label(eval_else);
                        self.emit_cond_false(else_expr, target);
                        self.place_label(end_label);
                    }
                    (None, Some(_)) => {
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, end_label);
                        if self.reachable {
                            self.emit_cond_false(then_expr, target);
                        }
                        self.place_label(end_label);
                    }
                    (None, None) => {
                        let else_label = self.new_label();
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, else_label);
                        if self.reachable {
                            self.emit_cond_false(then_expr, target);
                        }
                        if self.reachable {
                            self.emit_goto(end_label);
                        }
                        self.place_label(else_label);
                        self.emit_cond_false(else_expr, target);
                        self.place_label(end_label);
                    }
                }
                return;
            }
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    self.emit_cond_false(lhs, target);
                    if self.reachable {
                        self.emit_cond_false(rhs, target);
                    }
                    return;
                }
                BinOp::OrOr => {
                    let skip_rhs = self.new_label();
                    self.emit_cond_true(lhs, skip_rhs);
                    if self.reachable {
                        self.emit_cond_false(rhs, target);
                    }
                    self.place_label(skip_rhs);
                    return;
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, false, target);
                    return;
                }
                _ => {}
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => {
                self.emit_cond_true(inner, target);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        self.convert_stack(&ty, &JType::Boolean);
        self.pop_stack();
        self.emit_branch(0x99, target); // ifeq
    }

    fn emit_cond_true(&mut self, expr: &Expr, target: usize) {
        if let Some(value) = self.eval_const_int(expr) {
            if value != 0 {
                self.emit_goto(target);
            }
            return;
        }
        match expr {
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let then_const = self.eval_const_int(then_expr);
                let else_const = self.eval_const_int(else_expr);
                match (then_const, else_const) {
                    (Some(0), Some(0)) => {}
                    (Some(0), Some(_)) => {
                        self.emit_cond_false(cond, target);
                    }
                    (Some(_), Some(0)) => {
                        self.emit_cond_true(cond, target);
                    }
                    (Some(_), Some(_)) => {
                        self.emit_goto(target);
                    }
                    (Some(_), None) => {
                        self.emit_cond_true(cond, target);
                        if self.reachable {
                            self.emit_cond_true(else_expr, target);
                        }
                    }
                    (None, Some(0)) => {
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, end_label);
                        if self.reachable {
                            self.emit_cond_true(then_expr, target);
                        }
                        self.place_label(end_label);
                    }
                    (None, Some(_)) => {
                        self.emit_cond_false(cond, target);
                        if self.reachable {
                            self.emit_cond_true(then_expr, target);
                        }
                    }
                    (None, None) => {
                        let else_label = self.new_label();
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, else_label);
                        if self.reachable {
                            self.emit_cond_true(then_expr, target);
                        }
                        if self.reachable {
                            self.emit_goto(end_label);
                        }
                        self.place_label(else_label);
                        self.emit_cond_true(else_expr, target);
                        self.place_label(end_label);
                    }
                }
                return;
            }
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    let skip = self.new_label();
                    self.emit_cond_false(lhs, skip);
                    if self.reachable {
                        self.emit_cond_true(rhs, target);
                    }
                    self.place_label(skip);
                    return;
                }
                BinOp::OrOr => {
                    self.emit_cond_true(lhs, target);
                    if self.reachable {
                        self.emit_cond_true(rhs, target);
                    }
                    return;
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, true, target);
                    return;
                }
                _ => {}
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => {
                self.emit_cond_false(inner, target);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        self.convert_stack(&ty, &JType::Boolean);
        self.pop_stack();
        self.emit_branch(0x9a, target); // ifne
    }

    fn emit_compare_branch(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        op: BinOp,
        jump_on_true: bool,
        target: usize,
    ) {
        let lhs_ty = self.expr_type(lhs);
        let rhs_ty = self.expr_type(rhs);
        // Reference equality / null checks.
        let lhs_ref = lhs_ty.is_reference();
        let rhs_ref = rhs_ty.is_reference();
        if matches!(op, BinOp::Eq | BinOp::Ne)
            && ((lhs_ref && rhs_ref)
                || (lhs_ref && matches!(rhs, Expr::NullLit(_)))
                || (rhs_ref && matches!(lhs, Expr::NullLit(_))))
        {
            if matches!(rhs, Expr::NullLit(_)) || matches!(lhs, Expr::NullLit(_)) {
                let (value, is_lhs_null) = if matches!(rhs, Expr::NullLit(_)) {
                    (lhs, false)
                } else {
                    (rhs, true)
                };
                let _ = is_lhs_null;
                let saved_raw = self.raw_field_access;
                if self.concat_part_type(value).1 {
                    self.raw_field_access = true;
                }
                self.emit_expr(value);
                self.raw_field_access = saved_raw;
                self.pop_stack();
                let true_opcode = if op == BinOp::Eq { 0xc6 } else { 0xc7 }; // ifnull / ifnonnull
                let false_opcode = if op == BinOp::Eq { 0xc7 } else { 0xc6 };
                let opcode = if jump_on_true {
                    true_opcode
                } else {
                    false_opcode
                };
                self.emit_branch(opcode, target);
                return;
            }
            let saved_raw = self.raw_field_access;
            if self.concat_part_type(lhs).1 {
                self.raw_field_access = true;
            }
            self.emit_expr(lhs);
            self.raw_field_access = saved_raw;
            if self.concat_part_type(rhs).1 {
                self.raw_field_access = true;
            }
            self.emit_expr(rhs);
            self.raw_field_access = saved_raw;
            self.pop_stack();
            self.pop_stack();
            let opcode = match (op, jump_on_true) {
                (BinOp::Eq, true) | (BinOp::Ne, false) => 0xa5, // if_acmpeq
                _ => 0xa6,                                      // if_acmpne
            };
            self.emit_branch(opcode, target);
            return;
        }
        let lhs_num = if lhs_ty.is_reference() {
            unboxed_type(&lhs_ty).unwrap_or_else(|| lhs_ty.clone())
        } else {
            lhs_ty.clone()
        };
        let rhs_num = if rhs_ty.is_reference() {
            unboxed_type(&rhs_ty).unwrap_or_else(|| rhs_ty.clone())
        } else {
            rhs_ty.clone()
        };
        let operand_ty = numeric_promote(&lhs_num, &rhs_num);
        if matches!(operand_ty, JType::Long | JType::Float | JType::Double) {
            self.emit_expr_as(lhs, &operand_ty);
            self.emit_expr_as(rhs, &operand_ty);
            self.pop_stack();
            self.pop_stack();
            let compare_opcode = match (&operand_ty, op) {
                (JType::Long, _) => 0x94,                       // lcmp
                (JType::Float, BinOp::Lt | BinOp::Le) => 0x96,  // fcmpg
                (JType::Float, _) => 0x95,                      // fcmpl
                (JType::Double, BinOp::Lt | BinOp::Le) => 0x98, // dcmpg
                (JType::Double, _) => 0x97,                     // dcmpl
                _ => 0x94,
            };
            self.emit_op(compare_opcode);
            self.push_stack(VType::Int);
            self.pop_stack();
            let branch_opcode = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch_opcode, target);
            return;
        }
        // int-like comparison.
        let lhs_zero = matches!(lhs, Expr::IntLit(0, _));
        let rhs_zero = matches!(rhs, Expr::IntLit(0, _));
        if lhs_zero && !rhs_zero {
            self.emit_expr_as(rhs, &operand_ty);
            self.pop_stack();
            let swapped = swap_comparison(op);
            let branch = single_branch_opcode(swapped, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        if rhs_zero && !lhs_zero {
            self.emit_expr_as(lhs, &operand_ty);
            self.pop_stack();
            let branch = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        self.emit_expr_as(lhs, &operand_ty);
        self.emit_expr_as(rhs, &operand_ty);
        self.pop_stack();
        self.pop_stack();
        let opcode = match (op, jump_on_true) {
            (BinOp::Eq, true) | (BinOp::Ne, false) => 0x9f,
            (BinOp::Ne, true) | (BinOp::Eq, false) => 0xa0,
            (BinOp::Lt, true) | (BinOp::Ge, false) => 0xa1,
            (BinOp::Ge, true) | (BinOp::Lt, false) => 0xa2,
            (BinOp::Gt, true) | (BinOp::Le, false) => 0xa3,
            (BinOp::Le, true) | (BinOp::Gt, false) => 0xa4,
            _ => 0x9f,
        };
        self.emit_branch(opcode, target);
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn emit_block(&mut self, block: &Block) {
        self.push_scope();
        let scope_index = self.scopes.len() - 1;
        self.emit_block_contents(block);
        // javac's internalVisitBlock sets the pending position to the closing
        // brace and then closes locals; closing a local calls curCP() which
        // flushes the pending line marker while the code is still alive.
        let has_scope_local = self.scopes[scope_index]
            .iter()
            .any(|&index| !self.locals[index].is_constant);
        if has_scope_local && self.reachable && block.closing_line != 0 {
            self.set_line(block.closing_line);
            self.flush_line();
        }
        self.pop_scope();
    }

    fn emit_block_contents(&mut self, block: &Block) {
        self.emit_statements_no_scope(&block.statements);
    }

    fn emit_statements_no_scope(&mut self, statements: &[Stmt]) {
        for statement in statements {
            if !self.reachable {
                break;
            }
            self.emit_stmt(statement);
        }
    }

    fn emit_stmt(&mut self, statement: &Stmt) {
        self.call_generic_cache.borrow_mut().clear();
        let suppress_line = self.suppress_next_line;
        self.suppress_next_line = false;
        match statement {
            Stmt::Block(block) => self.emit_block(block),
            Stmt::LocalVar {
                ty,
                gtype_sig,
                declarations,
                line,
                flags,
            } => {
                let base_gtype = if is_var_type(ty) {
                    None
                } else {
                    Some(
                        gtype_sig
                            .as_deref()
                            .map(parse_type_signature)
                            .unwrap_or_else(|| GType::from_jtype(ty)),
                    )
                };
                for declaration in declarations {
                    let mut declaration_ty = ty.clone();
                    for _ in 0..declaration.dims {
                        declaration_ty = JType::Array(Box::new(declaration_ty));
                    }
                    let mut declaration_gtype = base_gtype
                        .clone()
                        .map(|mut gty| {
                            for _ in 0..declaration.dims {
                                gty = GType::Array(Box::new(gty));
                            }
                            gty
                        })
                        .unwrap_or_else(|| GType::from_jtype(&declaration_ty));
                    if let Some(init) = &declaration.init {
                        let init_ty = self.expr_type(init);
                        let declared_ty = if is_var_type(ty) {
                            init_ty.clone()
                        } else {
                            declaration_ty.clone()
                        };
                        if is_var_type(ty) {
                            declaration_gtype = self.expr_gtype(init);
                        }
                        let const_value = if *flags & 0x0010 != 0 {
                            self.eval_const(init)
                                .and_then(|value| coerce_const(value, &init_ty, &declared_ty))
                        } else {
                            None
                        };
                        if const_value.is_some() {
                            let start = self.code.len() as u32;
                            self.declare_local(&declaration.name, declared_ty, 0, start);
                            if let Some(local) = self.locals.last_mut() {
                                local.const_value = const_value;
                                local.is_constant = true;
                                local.gty = declaration_gtype;
                            }
                            continue;
                        }
                        self.set_line(declaration.line.max(*line));
                        let slot = self.allocate_slot(declared_ty.slots());
                        self.declare_local(&declaration.name, declared_ty.clone(), slot, u32::MAX);
                        let local_index = self.locals.len() - 1;
                        {
                            let expected = if !is_var_type(ty) && matches!(init, Expr::Call { .. })
                            {
                                Some(declaration_gtype.clone())
                            } else {
                                None
                            };
                            let saved_expected = self.expected_gtype.clone();
                            if let Some(expected) = expected {
                                self.expected_gtype = Some(expected);
                            }
                            self.emit_expr_as(init, &declared_ty);
                            self.expected_gtype = saved_expected;
                        }
                        self.emit_store(&declared_ty, slot);
                        let start = self.code.len() as u32;
                        self.locals[local_index].start = start;
                        self.locals[local_index].gty = declaration_gtype;
                    } else {
                        let slot = self.allocate_slot(declaration_ty.slots());
                        self.declare_local(&declaration.name, declaration_ty, slot, u32::MAX);
                        if let Some(local) = self.locals.last_mut() {
                            local.gty = declaration_gtype;
                        }
                    }
                }
            }
            Stmt::Expr { expr, line } => {
                self.set_line(*line);
                self.emit_expr_void(expr);
            }
            Stmt::Return { value, line } => {
                self.set_line(*line);
                let return_ty = self.method.return_ty.clone();
                let has_finalizers = !self.finalizers.is_empty();
                let needs_temp = self
                    .finalizers
                    .iter()
                    .any(|frame| !matches!(frame.kind, FinalizerKind::Empty));
                if let Some(value) = value {
                    self.emit_expr_as(value, &return_ty);
                    if needs_temp {
                        let temp_slot = self.allocate_slot(return_ty.slots());
                        self.push_scope();
                        let start_pc = self.code.len() as u32;
                        self.declare_local("", return_ty.clone(), temp_slot, start_pc);
                        self.emit_store(&return_ty, temp_slot);
                        self.unwind_finalizers(0);
                        self.set_line(*line);
                        self.emit_load(&return_ty, temp_slot);
                        self.pop_stack();
                        let opcode = return_opcode(&return_ty);
                        self.emit_op(opcode);
                        self.end_finalizer_gaps(0);
                        self.pop_scope();
                    } else {
                        self.pop_stack();
                        if has_finalizers {
                            self.unwind_finalizers(0);
                        }
                        self.set_line(*line);
                        let opcode = return_opcode(&return_ty);
                        self.emit_op(opcode);
                        if has_finalizers {
                            self.end_finalizer_gaps(0);
                        }
                    }
                } else {
                    if has_finalizers {
                        self.unwind_finalizers(0);
                    }
                    self.set_line(*line);
                    self.emit_op(0xb1);
                    if has_finalizers {
                        self.end_finalizer_gaps(0);
                    }
                }
                self.reachable = false;
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                line,
            } => {
                self.set_line(cond.line().max(*line));
                if let Some(condition) = self.eval_const_int(cond) {
                    if condition != 0 {
                        self.emit_stmt(then_branch);
                    } else if let Some(else_branch) = else_branch {
                        self.emit_stmt(else_branch);
                    }
                    return;
                }
                let else_label = self.new_label();
                self.emit_cond_false(cond, else_label);
                self.emit_stmt(then_branch);
                let then_completes = self.reachable;
                if let Some(else_branch) = else_branch {
                    let end_label = self.new_label();
                    if then_completes {
                        self.emit_goto(end_label);
                    }
                    self.place_label(else_label);
                    self.emit_stmt(else_branch);
                    if then_completes {
                        self.place_label(end_label);
                    }
                } else {
                    self.place_label(else_label);
                    if then_completes && self.reachable {
                        self.suppress_next_line = true;
                    }
                }
            }
            Stmt::While { cond, body, line } => {
                let head = self.new_label();
                let end = self.new_label();
                self.place_label(head);
                self.mark_frame_needed(head);
                self.set_line(cond.line().max(*line));
                self.emit_cond_false(cond, end);
                if self.reachable {
                    self.loops.push(LoopContext {
                        break_label: end,
                        continue_label: Some(head),
                        finalizer_depth: self.finalizers.len(),
                        scope_depth: self.scopes.len(),
                        is_switch: false,
                    });
                    self.emit_stmt(body);
                    self.loops.pop();
                    if self.reachable {
                        self.emit_goto_no_chain(head);
                    }
                }
                self.place_label(end);
            }
            Stmt::DoWhile { body, cond, line } => {
                let body_label = self.new_label();
                let end_label = self.new_label();
                self.place_label(body_label);
                self.mark_frame_needed(body_label);
                self.loops.push(LoopContext {
                    break_label: end_label,
                    continue_label: Some(body_label),
                    finalizer_depth: self.finalizers.len(),
                    scope_depth: self.scopes.len(),
                    is_switch: false,
                });
                self.emit_stmt(body);
                self.loops.pop();
                if self.reachable {
                    self.set_line(cond.line().max(*line));
                    self.emit_cond_true(cond, body_label);
                }
                self.place_label(end_label);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                line,
            } => {
                self.push_scope();
                for statement in init {
                    self.emit_stmt(statement);
                }
                let head = self.new_label();
                let update_label = self.new_label();
                let end = self.new_label();
                self.place_label(head);
                self.mark_frame_needed(head);
                if let Some(cond) = cond {
                    self.set_line(cond.line().max(*line));
                    self.emit_cond_false(cond, end);
                }
                if self.reachable {
                    self.loops.push(LoopContext {
                        break_label: end,
                        continue_label: Some(update_label),
                        finalizer_depth: self.finalizers.len(),
                        scope_depth: self.scopes.len(),
                        is_switch: false,
                    });
                    self.emit_stmt(body);
                    self.loops.pop();
                    self.place_label(update_label);
                    if self.reachable {
                        for expr in update {
                            self.set_line(expr.line());
                            self.emit_expr_void(expr);
                        }
                        self.emit_goto_no_chain(head);
                    }
                }
                self.place_label(end);
                self.pop_scope();
            }
            Stmt::EnhancedFor {
                var_name,
                var_ty,
                gtype_sig,
                iterable,
                body,
                line,
            } => {
                let iter_ty = self.expr_type(iterable);
                self.push_scope();
                if let JType::Array(element) = iter_ty.clone() {
                    let array_element = element.as_ref().clone();
                    let element_ty = if is_var_type(var_ty) {
                        array_element.clone()
                    } else {
                        var_ty.clone()
                    };
                    self.set_line(*line);
                    self.emit_expr(iterable);
                    let array_slot = self.allocate_slot(1);
                    self.emit_store(&iter_ty, array_slot);
                    let start = self.code.len() as u32;
                    self.declare_local("", iter_ty.clone(), array_slot, start);
                    let length_slot = self.allocate_slot(1);
                    self.emit_load(&iter_ty, array_slot);
                    self.pop_stack();
                    self.emit_op(0xbe);
                    self.push_stack(VType::Int);
                    self.emit_store(&JType::Int, length_slot);
                    let start = self.code.len() as u32;
                    self.declare_local("", JType::Int, length_slot, start);
                    let index_slot = self.allocate_slot(1);
                    self.emit_int(0);
                    self.emit_store(&JType::Int, index_slot);
                    let start = self.code.len() as u32;
                    self.declare_local("", JType::Int, index_slot, start);
                    let head = self.new_label();
                    let cont = self.new_label();
                    let end = self.new_label();
                    self.place_label(head);
                    self.mark_frame_needed(head);
                    self.emit_load(&JType::Int, index_slot);
                    self.emit_load(&JType::Int, length_slot);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_branch(0xa2, end);
                    let var_slot = self.allocate_slot(element_ty.slots());
                    self.emit_load(&iter_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_load_opcode(&array_element));
                    self.push_stack(VType::from_jtype(&array_element));
                    self.convert_stack_line(&array_element, &element_ty, Some(*line));
                    self.emit_store(&element_ty, var_slot);
                    self.push_scope();
                    let start = self.code.len() as u32;
                    self.declare_local(var_name, element_ty.clone(), var_slot, start);
                    let loop_gtype = if is_var_type(var_ty) {
                        match self.expr_gtype(iterable) {
                            GType::Array(element) => *element,
                            _ => GType::from_jtype(&array_element),
                        }
                    } else {
                        gtype_sig
                            .as_deref()
                            .map(parse_type_signature)
                            .unwrap_or_else(|| GType::from_jtype(var_ty))
                    };
                    if let Some(local) = self.locals.last_mut() {
                        local.gty = loop_gtype;
                    }
                    self.loops.push(LoopContext {
                        break_label: end,
                        continue_label: Some(cont),
                        finalizer_depth: self.finalizers.len(),
                        scope_depth: self.scopes.len(),
                        is_switch: false,
                    });
                    self.emit_stmt(body);
                    self.loops.pop();
                    self.pop_scope();
                    if self.reachable {
                        self.place_label(cont);
                        self.set_line(*line);
                        self.emit_u1(0x84, index_slot as u8);
                        self.code.push(1);
                        self.emit_goto_no_chain(head);
                    }
                    self.pop_scope();
                    self.place_label(end);
                } else {
                    let iterable_gtype = self.expr_gtype(iterable);
                    let iterable_element_gtype = self
                        .gtype_as_super_args(&iterable_gtype, "java/lang/Iterable")
                        .and_then(|args| args.into_iter().next())
                        .unwrap_or_else(|| GType::object("java/lang/Object"));
                    let source_element_ty = iterable_element_gtype.erase(&self.type_bounds);
                    let source_element_ty = if source_element_ty.is_reference() {
                        source_element_ty
                    } else {
                        JType::Object("java/lang/Object".into())
                    };
                    let element_ty = if is_var_type(var_ty) {
                        source_element_ty.clone()
                    } else {
                        var_ty.clone()
                    };
                    let owner = match &iter_ty {
                        JType::Object(name) => name.clone(),
                        _ => "java/lang/Iterable".into(),
                    };
                    self.set_line(*line);
                    self.emit_expr_typed(iterable);
                    self.pop_stack();
                    let iterator_ty = JType::Object("java/util/Iterator".into());
                    let iterator_slot = self.allocate_slot(1);
                    if external_is_interface(&owner)
                        || self
                            .program
                            .class_by_internal(&owner)
                            .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
                    {
                        let method = self.pool.interface_methodref(
                            &owner,
                            "iterator",
                            "()Ljava/util/Iterator;",
                        );
                        self.emit_u2(0xb9, method);
                        self.code.push(1);
                        self.code.push(0);
                    } else {
                        let method =
                            self.pool
                                .methodref(&owner, "iterator", "()Ljava/util/Iterator;");
                        self.emit_u2(0xb6, method);
                    }
                    self.push_stack(VType::Object("java/util/Iterator".into()));
                    self.emit_store(&iterator_ty, iterator_slot);
                    let start = self.code.len() as u32;
                    self.declare_local("", iterator_ty.clone(), iterator_slot, start);
                    let head = self.new_label();
                    let end = self.new_label();
                    self.place_label(head);
                    self.mark_frame_needed(head);
                    self.emit_load(&iterator_ty, iterator_slot);
                    self.pop_stack();
                    let has_next =
                        self.pool
                            .interface_methodref("java/util/Iterator", "hasNext", "()Z");
                    self.emit_u2(0xb9, has_next);
                    self.code.push(1);
                    self.code.push(0);
                    self.push_stack(VType::Int);
                    self.pop_stack();
                    self.emit_branch(0x99, end);
                    let var_slot = self.allocate_slot(element_ty.slots());
                    self.emit_load(&iterator_ty, iterator_slot);
                    self.pop_stack();
                    let next = self.pool.interface_methodref(
                        "java/util/Iterator",
                        "next",
                        "()Ljava/lang/Object;",
                    );
                    self.emit_u2(0xb9, next);
                    self.code.push(1);
                    self.code.push(0);
                    self.push_stack(VType::Object("java/lang/Object".into()));
                    if source_element_ty != JType::Object("java/lang/Object".into()) {
                        let target = match &source_element_ty {
                            JType::Object(name) => name.clone(),
                            other => other.descriptor(),
                        };
                        let class_index = self.pool.class(&target);
                        self.emit_u2(0xc0, class_index);
                        if let Some(top) = self.stack.last_mut() {
                            *top = VType::from_jtype(&source_element_ty);
                        }
                    }
                    self.convert_stack_line(&source_element_ty, &element_ty, Some(*line));
                    self.emit_store(&element_ty, var_slot);
                    self.push_scope();
                    let start = self.code.len() as u32;
                    self.declare_local(var_name, element_ty.clone(), var_slot, start);
                    if let Some(local) = self.locals.last_mut() {
                        local.gty = if is_var_type(var_ty) {
                            iterable_element_gtype.clone()
                        } else {
                            gtype_sig
                                .as_deref()
                                .map(parse_type_signature)
                                .unwrap_or_else(|| GType::from_jtype(var_ty))
                        };
                    }
                    self.loops.push(LoopContext {
                        break_label: end,
                        continue_label: Some(head),
                        finalizer_depth: self.finalizers.len(),
                        scope_depth: self.scopes.len(),
                        is_switch: false,
                    });
                    self.emit_stmt(body);
                    self.loops.pop();
                    self.pop_scope();
                    if self.reachable {
                        if let Stmt::Block(block) = body.as_ref() {
                            self.set_line(block.closing_line);
                        }
                        self.emit_goto_no_chain(head);
                    }
                    self.pop_scope();
                    self.place_label(end);
                }
            }
            Stmt::Assert {
                cond,
                message,
                line,
            } => {
                let const_cond = self.eval_const_int(cond);
                if matches!(const_cond, Some(value) if value != 0) {
                    return;
                }
                self.set_line(*line);
                let end = self.new_label();
                let assert_owner = self
                    .class
                    .assertions_disabled_owner
                    .clone()
                    .unwrap_or_else(|| self.class.internal_name.clone());
                let field = self
                    .pool
                    .fieldref(&assert_owner, "$assertionsDisabled", "Z");
                self.emit_u2(0xb2, field);
                self.push_stack(VType::Int);
                self.pop_stack();
                self.emit_branch(0x9a, end);
                if !matches!(const_cond, Some(0)) {
                    self.set_line(*line);
                    self.emit_cond_true(cond, end);
                }
                let error_class = self.pool.class("java/lang/AssertionError");
                self.emit_u2(0xbb, error_class);
                self.push_stack(VType::Object("java/lang/AssertionError".into()));
                self.emit_op(0x59);
                if let Some(top) = self.stack.last() {
                    self.push_stack(top.clone());
                }
                if let Some(message) = message {
                    let message_ty = self.expr_type(message);
                    let (target_ty, descriptor) = match &message_ty {
                        JType::Boolean => (JType::Boolean, "(Z)V"),
                        JType::Char => (JType::Char, "(C)V"),
                        JType::Byte | JType::Short | JType::Int => (JType::Int, "(I)V"),
                        JType::Long => (JType::Long, "(J)V"),
                        JType::Float => (JType::Float, "(F)V"),
                        JType::Double => (JType::Double, "(D)V"),
                        _ => (
                            JType::Object("java/lang/Object".into()),
                            "(Ljava/lang/Object;)V",
                        ),
                    };
                    self.emit_expr_as(message, &target_ty);
                    let ctor =
                        self.pool
                            .methodref("java/lang/AssertionError", "<init>", descriptor);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_u2(0xb7, ctor);
                } else {
                    let ctor = self
                        .pool
                        .methodref("java/lang/AssertionError", "<init>", "()V");
                    self.pop_stack();
                    self.emit_u2(0xb7, ctor);
                }
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Object("java/lang/AssertionError".into());
                }
                self.pop_stack();
                self.emit_op(0xbf);
                self.reachable = false;
                self.place_label(end);
            }
            Stmt::Switch {
                selector,
                cases,
                line,
            } => {
                let selector_ty_early = self.expr_type(selector);
                let has_null_label = cases.iter().any(|case| {
                    case.labels
                        .iter()
                        .flatten()
                        .any(|label| matches!(label, Expr::NullLit(_)))
                });
                if has_null_label && selector_ty_early.is_reference() {
                    self.emit_pattern_switch(selector, cases, *line, &selector_ty_early);
                    return;
                }
                if is_string(&selector_ty_early) {
                    self.emit_string_switch(selector, cases, *line);
                    return;
                }
                let case_labels: Vec<usize> = (0..cases.len()).map(|_| self.new_label()).collect();
                let end = self.new_label();
                let default_case = cases
                    .iter()
                    .position(|case| case.labels.iter().any(Option::is_none));
                let default_label = default_case.map_or(end, |index| case_labels[index]);
                let mut keyed: Vec<(i64, usize)> = Vec::new();
                let selector_ty = selector_ty_early;
                let enum_info = match &selector_ty {
                    JType::Object(name) if self.program.is_enum_type(name) => Some(name.clone()),
                    _ => None,
                };
                let mut compile_time_enum = false;
                let mut runtime_map: Option<(String, String)> = None;
                let mut compiled_enum_values: Option<Vec<String>> = None;
                if let Some(enum_name) = &enum_info {
                    let source_enum = self
                        .program
                        .class_by_internal(enum_name)
                        .filter(|class| class.flags & crate::model::ACC_ENUM != 0);
                    compile_time_enum = source_enum.is_some()
                        && self.program.top_root(enum_name)
                            == self.program.top_root(&self.class.internal_name);
                    if compile_time_enum {
                        compiled_enum_values = Some(
                            source_enum
                                .map(|class| {
                                    class
                                        .enum_constants
                                        .iter()
                                        .map(|constant| constant.name.clone())
                                        .collect()
                                })
                                .unwrap_or_default(),
                        );
                    } else {
                        runtime_map = Some(self.program.enum_switch_for(
                            &self.class.internal_name,
                            enum_name,
                            *line,
                        ));
                    }
                    for (index, case) in cases.iter().enumerate() {
                        for label in case.labels.iter().flatten() {
                            let Some(constant) = enum_case_constant_name(label) else {
                                continue;
                            };
                            let value = if compile_time_enum {
                                compiled_enum_values
                                    .as_ref()
                                    .and_then(|names| {
                                        names.iter().position(|name| name == &constant)
                                    })
                                    .map_or(0, |value| value as i64)
                            } else {
                                i64::from(self.program.enum_switch_case_value(
                                    &self.class.internal_name,
                                    enum_name,
                                    &constant,
                                ))
                            };
                            keyed.push((value, index));
                        }
                    }
                } else {
                    for (index, case) in cases.iter().enumerate() {
                        for label in case.labels.iter().flatten() {
                            if let Some(value) = self.eval_const_int(label) {
                                keyed.push((value, index));
                            }
                        }
                    }
                }
                self.set_line(*line);
                if let Some(enum_name) = &enum_info {
                    if compile_time_enum {
                        self.emit_expr_typed(selector);
                        let ordinal = self.pool.methodref(enum_name, "ordinal", "()I");
                        self.pop_stack();
                        self.emit_u2(0xb6, ordinal);
                        self.push_stack(VType::Int);
                        self.pop_stack();
                    } else {
                        let (helper, field_name) = runtime_map.as_ref().unwrap();
                        let field = self.pool.fieldref(helper, field_name, "[I");
                        self.emit_u2(0xb2, field);
                        self.push_stack(VType::Object("[I".into()));
                        self.emit_expr_typed(selector);
                        let ordinal = self.pool.methodref(enum_name, "ordinal", "()I");
                        self.pop_stack();
                        self.emit_u2(0xb6, ordinal);
                        self.push_stack(VType::Int);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_op(0x2e);
                        self.push_stack(VType::Int);
                        self.pop_stack();
                    }
                } else {
                    self.emit_expr_as(selector, &JType::Int);
                    self.pop_stack();
                }
                if cases.is_empty() {
                    self.emit_op(0x57);
                }
                if !cases.is_empty() {
                    for &label in &case_labels {
                        self.reference_label(label, Vec::new());
                    }
                    if default_case.is_none() {
                        self.reference_label(end, Vec::new());
                    }
                    self.emit_switch_instruction(&keyed, &case_labels, default_label);
                }
                self.loops.push(LoopContext {
                    break_label: end,
                    continue_label: None,
                    finalizer_depth: self.finalizers.len(),
                    scope_depth: self.scopes.len(),
                    is_switch: true,
                });
                for (index, case) in cases.iter().enumerate() {
                    self.place_label(case_labels[index]);
                    let is_last_case = index + 1 == cases.len();
                    let statement_count = case.statements.len();
                    for (position, statement) in case.statements.iter().enumerate() {
                        if !self.reachable {
                            break;
                        }
                        let trailing_break = is_last_case
                            && position + 1 == statement_count
                            && matches!(statement, Stmt::Break { .. });
                        if trailing_break {
                            self.reference_label(end, Vec::new());
                            self.reachable = false;
                            break;
                        }
                        self.emit_stmt(statement);
                    }
                    if case.is_arrow && !is_last_case && self.reachable {
                        self.emit_goto(end);
                        self.reachable = false;
                    }
                }
                self.loops.pop();
                self.place_label(end);
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                end_line,
                line,
            } => {
                if !resources.is_empty() && catches.is_empty() && finally.is_none() {
                    self.emit_twr(resources, body, *line, resources.len() > 1);
                    return;
                }
                let start_pc = self.code.len() as u32;
                let try_entry_defined = self.defined.clone();
                let throwable_ty = JType::Object("java/lang/Throwable".into());
                let end_label = self.new_label();
                self.finalizers.push(FinalizerFrame {
                    gaps: Vec::new(),
                    kind: match finally {
                        Some(finally) => FinalizerKind::Block(finally.clone()),
                        None => FinalizerKind::Empty,
                    },
                });
                if !resources.is_empty() {
                    self.emit_twr(resources, body, *line, resources.len() > 1);
                } else {
                    self.emit_block(body);
                }
                let end_pc = self.code.len() as u32;
                let body_gaps = self
                    .finalizers
                    .last()
                    .map_or_else(Vec::new, |frame| frame.gaps.clone());
                if self.reachable {
                    let index = self.finalizers.len() - 1;
                    if finally.is_some() {
                        self.emit_finalizer_body(index);
                    } else {
                        self.finalizers[index].gaps.push(self.code.len() as u32);
                    }
                    if self.reachable {
                        self.set_line(*end_line);
                        self.emit_goto_no_chain(end_label);
                    }
                    self.finish_finalizer_gap(index);
                }
                for (catch_position, clause) in catches.iter().enumerate() {
                    let handler_label = self.new_label();
                    let effective_ty = self.common_supertype_of(&clause.types);
                    let handler_ty = match &effective_ty {
                        JType::Object(name) => name.clone(),
                        _ => "java/lang/Throwable".into(),
                    };
                    let catch_indices: Vec<u16> = clause
                        .types
                        .iter()
                        .map(|ty| match ty {
                            JType::Object(name) => self.pool.class(name),
                            other => self.pool.class(&other.descriptor()),
                        })
                        .collect();
                    self.place_handler_label_defined(
                        handler_label,
                        alloc::vec![VType::Object(handler_ty.clone())],
                        try_entry_defined.clone(),
                    );
                    self.push_split_handlers_multi(
                        start_pc,
                        end_pc,
                        &body_gaps,
                        handler_label,
                        &catch_indices,
                    );
                    self.set_line(clause.line);
                    self.push_scope();
                    let slot = self.allocate_slot(effective_ty.slots());
                    self.emit_store(&effective_ty, slot);
                    let start_local = self.code.len() as u32;
                    self.declare_local(&clause.name, effective_ty.clone(), slot, start_local);
                    self.emit_block(&clause.body);
                    self.pop_scope();
                    if finally.is_some() {
                        if self.reachable {
                            let index = self.finalizers.len() - 1;
                            self.emit_finalizer_body(index);
                            if self.reachable {
                                self.set_line(*end_line);
                                self.emit_goto(end_label);
                            }
                            self.finish_finalizer_gap(index);
                        }
                    } else if self.reachable && catch_position + 1 < catches.len() {
                        self.set_line(*end_line);
                        self.emit_goto(end_label);
                    }
                }
                let has_finally = finally.is_some();
                if let Some(finally_block) = finally {
                    if start_pc != end_pc {
                        let index = self.finalizers.len() - 1;
                        let finally_handler = self.new_label();
                        self.place_handler_label_defined(
                            finally_handler,
                            alloc::vec![VType::Object("java/lang/Throwable".into())],
                            try_entry_defined.clone(),
                        );
                        self.set_line(block_first_line(finally_block));
                        self.push_scope();
                        let slot = self.allocate_fresh_slot(1);
                        self.emit_store(&throwable_ty, slot);
                        let start_local = self.code.len() as u32;
                        self.declare_local("", throwable_ty.clone(), slot, start_local);
                        self.emit_finalizer_body(index);
                        if self.reachable {
                            self.set_line(finally_block.closing_line);
                            self.emit_load(&throwable_ty, slot);
                            self.pop_stack();
                            self.emit_op(0xbf);
                        }
                        self.reachable = false;
                        self.pop_scope();
                        let gaps = self.finalizers[index].gaps.clone();
                        let mut startseg = start_pc;
                        let mut gap_index = 0usize;
                        while gap_index + 1 < gaps.len() {
                            let gap_start = gaps[gap_index];
                            let gap_end = gaps[gap_index + 1];
                            if startseg < gap_start {
                                self.pending_handlers.push(PendingHandler {
                                    start: startseg,
                                    end: gap_start,
                                    handler: finally_handler,
                                    catch_index: 0,
                                });
                            }
                            startseg = gap_end;
                            gap_index += 2;
                        }
                        if gap_index < gaps.len() {
                            let gap_start = gaps[gap_index];
                            if startseg < gap_start {
                                self.pending_handlers.push(PendingHandler {
                                    start: startseg,
                                    end: gap_start,
                                    handler: finally_handler,
                                    catch_index: 0,
                                });
                            }
                        }
                    }
                }
                if has_finally || !has_finally {
                    self.finalizers.pop();
                }
                self.set_line(*end_line);
                self.place_label(end_label);
            }
            Stmt::Break { line } => {
                if let Some(loops) = self.loops.last() {
                    let target = loops.break_label;
                    let depth = loops.finalizer_depth;
                    let scope_depth = loops.scope_depth;
                    let is_switch = loops.is_switch;
                    self.clear_locals_below_scope(scope_depth);
                    self.unwind_finalizers(depth);
                    if !suppress_line {
                        self.set_line(*line);
                    }
                    if is_switch {
                        self.emit_switch_break_goto(target);
                    } else {
                        self.emit_break_goto(target);
                    }
                    self.end_finalizer_gaps(depth);
                    self.reachable = false;
                } else {
                    self.set_line(*line);
                }
            }
            Stmt::Continue { line } => {
                if let Some((target, depth, scope_depth)) =
                    self.loops.iter().rev().find_map(|loops| {
                        loops
                            .continue_label
                            .map(|label| (label, loops.finalizer_depth, loops.scope_depth))
                    })
                {
                    self.clear_locals_below_scope(scope_depth);
                    self.unwind_finalizers(depth);
                    if !suppress_line {
                        self.set_line(*line);
                    }
                    self.emit_break_goto(target);
                    self.end_finalizer_gaps(depth);
                    self.reachable = false;
                } else {
                    self.set_line(*line);
                }
            }
            Stmt::Throw { value, line } => {
                self.set_line(*line);
                self.emit_expr(value);
                self.pop_stack();
                self.emit_op(0xbf);
                self.reachable = false;
            }
            Stmt::Empty(line) => {
                if *line != 0 {
                    self.set_line(*line);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallKind {
    Static,
    Virtual,
    Special,
}

fn external_is_interface(name: &str) -> bool {
    let simple = name.rsplit('/').next().unwrap_or(name);
    matches!(
        simple,
        "Iterable"
            | "Collection"
            | "List"
            | "Set"
            | "SortedSet"
            | "NavigableSet"
            | "Queue"
            | "Deque"
            | "Map"
            | "Iterator"
            | "CharSequence"
            | "Runnable"
            | "Comparable"
            | "AutoCloseable"
            | "Closeable"
            | "Function"
            | "IntUnaryOperator"
            | "Consumer"
            | "Supplier"
            | "Predicate"
    )
}

fn constructor_call(statement: &Stmt) -> Option<(bool, &[Expr], Option<&Expr>)> {
    let Stmt::Expr {
        expr: Expr::Call { callee, args, .. },
        ..
    } = statement
    else {
        return None;
    };
    match callee.as_ref() {
        Expr::Super(_) => Some((false, args, None)),
        Expr::This(_) => Some((true, args, None)),
        Expr::SuperQualifier(qualifier, _) => Some((false, args, Some(qualifier.as_ref()))),
        _ => None,
    }
}

fn first_line(statement: &Stmt) -> u32 {
    match statement {
        Stmt::Expr { line, .. } => *line,
        _ => 0,
    }
}

fn statement_line(statement: &Stmt) -> u32 {
    match statement {
        Stmt::Block(block) => block
            .statements
            .first()
            .map_or(block.closing_line, statement_line),
        Stmt::LocalVar { line, .. }
        | Stmt::Expr { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::If { line, .. }
        | Stmt::While { line, .. }
        | Stmt::DoWhile { line, .. }
        | Stmt::For { line, .. }
        | Stmt::EnhancedFor { line, .. }
        | Stmt::Break { line }
        | Stmt::Continue { line }
        | Stmt::Throw { line, .. }
        | Stmt::Try { line, .. }
        | Stmt::Switch { line, .. }
        | Stmt::Assert { line, .. } => *line,
        Stmt::Empty(line) => *line,
    }
}

fn block_first_line(block: &Block) -> u32 {
    block
        .statements
        .first()
        .map_or(block.closing_line, statement_line)
}

fn java_string_hash(value: &str) -> i32 {
    let mut hash: i32 = 0;
    for unit in value.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    hash
}

fn enum_case_constant_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(name, _) => Some(name.clone()),
        Expr::Field { name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn make_ctor_descriptor(arg_types: &[JType]) -> String {
    let mut descriptor = String::from("(");
    for ty in arg_types {
        descriptor.push_str(&ty.descriptor());
    }
    descriptor.push_str(")V");
    descriptor
}

fn is_string(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "java/lang/String" || name == "String")
}

fn is_string_concat_reference(ty: &JType) -> bool {
    match ty {
        JType::Object(name) => matches!(
            name.as_str(),
            "java/lang/String"
                | "String"
                | "java/lang/Boolean"
                | "java/lang/Byte"
                | "java/lang/Short"
                | "java/lang/Character"
                | "java/lang/Integer"
                | "java/lang/Long"
                | "java/lang/Float"
                | "java/lang/Double"
        ),
        _ => false,
    }
}

fn descriptor_param_count(descriptor: &str) -> usize {
    let inner = descriptor
        .strip_prefix('(')
        .unwrap_or(descriptor)
        .split(')')
        .next()
        .unwrap_or("");
    let bytes = inner.as_bytes();
    let mut index = 0usize;
    let mut count = 0usize;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index] == b'[' {
            index += 1;
        }
        if index < bytes.len() && bytes[index] == b'L' {
            while index < bytes.len() && bytes[index] != b';' {
                index += 1;
            }
            index += 1;
        } else {
            index += 1;
        }
        count += 1;
    }
    count
}

fn is_var_type(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "var")
}

fn unboxed_type(ty: &JType) -> Option<JType> {
    match ty {
        JType::Boolean
        | JType::Byte
        | JType::Short
        | JType::Char
        | JType::Int
        | JType::Long
        | JType::Float
        | JType::Double => Some(ty.clone()),
        JType::Object(name) => Some(match name.as_str() {
            "java/lang/Boolean" => JType::Boolean,
            "java/lang/Byte" => JType::Byte,
            "java/lang/Short" => JType::Short,
            "java/lang/Character" => JType::Char,
            "java/lang/Integer" => JType::Int,
            "java/lang/Long" => JType::Long,
            "java/lang/Float" => JType::Float,
            "java/lang/Double" => JType::Double,
            _ => return None,
        }),
        _ => None,
    }
}

fn box_if_primitive(ty: &JType) -> JType {
    let name = match ty {
        JType::Boolean => "java/lang/Boolean",
        JType::Byte => "java/lang/Byte",
        JType::Short => "java/lang/Short",
        JType::Char => "java/lang/Character",
        JType::Int => "java/lang/Integer",
        JType::Long => "java/lang/Long",
        JType::Float => "java/lang/Float",
        JType::Double => "java/lang/Double",
        _ => return ty.clone(),
    };
    JType::Object(name.to_string())
}
fn box_gtype(ty: &GType) -> GType {
    match ty {
        GType::Primitive(prim) => GType::from_jtype(&box_if_primitive(prim)),
        other => other.clone(),
    }
}

fn subrange_conditional_type(
    then_prim: &JType,
    else_prim: &JType,
    then_expr: &Expr,
    else_expr: &Expr,
    method_gen: &MethodGen<'_>,
) -> Option<JType> {
    let small = |ty: &JType| matches!(ty, JType::Byte | JType::Short | JType::Char);
    if small(then_prim) && *else_prim == JType::Int {
        let value = method_gen.eval_const_int(else_expr)?;
        if const_fits_subrange(value, then_prim) {
            return Some(then_prim.clone());
        }
    }
    if small(else_prim) && *then_prim == JType::Int {
        let value = method_gen.eval_const_int(then_expr)?;
        if const_fits_subrange(value, else_prim) {
            return Some(else_prim.clone());
        }
    }
    None
}

fn const_fits_subrange(value: i64, ty: &JType) -> bool {
    match ty {
        JType::Byte => (-128..=127).contains(&value),
        JType::Short => (-32768..=32767).contains(&value),
        JType::Char => (0..=65535).contains(&value),
        _ => false,
    }
}

fn is_numeric_type(ty: &JType) -> bool {
    matches!(
        ty,
        JType::Byte
            | JType::Short
            | JType::Char
            | JType::Int
            | JType::Long
            | JType::Float
            | JType::Double
    )
}

fn const_to_i32_inner(value: &ConstValue) -> Option<i32> {
    match value {
        ConstValue::Integer(value) => Some(*value),
        ConstValue::Long(value) => Some(*value as i32),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits) as i32),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits) as i32),
        ConstValue::String(_) => None,
    }
}

fn const_to_i64(value: &ConstValue) -> Option<i64> {
    match value {
        ConstValue::Integer(value) => Some(i64::from(*value)),
        ConstValue::Long(value) => Some(*value),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits) as i64),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits) as i64),
        ConstValue::String(_) => None,
    }
}

fn const_to_f32(value: &ConstValue) -> Option<f32> {
    match value {
        ConstValue::Integer(value) => Some(*value as f32),
        ConstValue::Long(value) => Some(*value as f32),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits)),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits) as f32),
        ConstValue::String(_) => None,
    }
}

fn const_to_f64(value: &ConstValue) -> Option<f64> {
    match value {
        ConstValue::Integer(value) => Some(f64::from(*value)),
        ConstValue::Long(value) => Some(*value as f64),
        ConstValue::Float(bits) => Some(f64::from(f32::from_bits(*bits))),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits)),
        ConstValue::String(_) => None,
    }
}

fn coerce_integral_i32(value: i32, target: &JType) -> i32 {
    match target {
        JType::Byte => i32::from(value as i8),
        JType::Short => i32::from(value as i16),
        JType::Char => i32::from(value as u16),
        _ => value,
    }
}

fn coerce_const(value: ConstValue, from: &JType, to: &JType) -> Option<ConstValue> {
    if from == to {
        return match (to, value) {
            (JType::Boolean, ConstValue::Integer(value)) => {
                Some(ConstValue::Integer(i32::from(value != 0)))
            }
            (_, value) => Some(value),
        };
    }
    match to {
        JType::Boolean => {
            if *from == JType::Boolean {
                let value = const_to_i32_inner(&value)?;
                Some(ConstValue::Integer(i32::from(value != 0)))
            } else {
                None
            }
        }
        JType::Byte | JType::Short | JType::Char | JType::Int => {
            if !is_numeric_type(from) {
                return None;
            }
            let int_value = match &value {
                ConstValue::Integer(value) => *value,
                ConstValue::Long(value) => *value as i32,
                ConstValue::Float(bits) => f32::from_bits(*bits) as i32,
                ConstValue::Double(bits) => f64::from_bits(*bits) as i32,
                ConstValue::String(_) => return None,
            };
            Some(ConstValue::Integer(coerce_integral_i32(int_value, to)))
        }
        JType::Long => {
            if !is_numeric_type(from) {
                return None;
            }
            Some(ConstValue::Long(match value {
                ConstValue::Integer(value) => i64::from(value),
                ConstValue::Long(value) => value,
                ConstValue::Float(bits) => f32::from_bits(bits) as i64,
                ConstValue::Double(bits) => f64::from_bits(bits) as i64,
                ConstValue::String(_) => return None,
            }))
        }
        JType::Float => {
            if !is_numeric_type(from) {
                return None;
            }
            let converted = match value {
                ConstValue::Integer(value) => value as f32,
                ConstValue::Long(value) => value as f32,
                ConstValue::Float(bits) => f32::from_bits(bits),
                ConstValue::Double(bits) => f64::from_bits(bits) as f32,
                ConstValue::String(_) => return None,
            };
            Some(ConstValue::Float(converted.to_bits()))
        }
        JType::Double => {
            if !is_numeric_type(from) {
                return None;
            }
            let converted = match value {
                ConstValue::Integer(value) => f64::from(value),
                ConstValue::Long(value) => value as f64,
                ConstValue::Float(bits) => f64::from(f32::from_bits(bits)),
                ConstValue::Double(bits) => f64::from_bits(bits),
                ConstValue::String(_) => return None,
            };
            Some(ConstValue::Double(converted.to_bits()))
        }
        JType::Object(name) if name == "java/lang/String" => match value {
            ConstValue::String(value) => Some(ConstValue::String(value)),
            _ if *from == JType::Object("java/lang/String".into()) => match value {
                ConstValue::String(value) => Some(ConstValue::String(value)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

fn compare_numeric(left: &ConstValue, right: &ConstValue, op: BinOp, ty: &JType) -> Option<bool> {
    macro_rules! compare {
        ($l:expr, $r:expr) => {
            match op {
                BinOp::Eq => $l == $r,
                BinOp::Ne => $l != $r,
                BinOp::Lt => $l < $r,
                BinOp::Le => $l <= $r,
                BinOp::Gt => $l > $r,
                BinOp::Ge => $l >= $r,
                _ => return None,
            }
        };
    }
    match ty {
        JType::Long => {
            let left = const_to_i64(left)?;
            let right = const_to_i64(right)?;
            Some(compare!(left, right))
        }
        JType::Float => {
            let left = const_to_f32(left)?;
            let right = const_to_f32(right)?;
            Some(compare!(left, right))
        }
        JType::Double => {
            let left = const_to_f64(left)?;
            let right = const_to_f64(right)?;
            Some(compare!(left, right))
        }
        _ => {
            let left = const_to_i32_inner(left)?;
            let right = const_to_i32_inner(right)?;
            Some(compare!(left, right))
        }
    }
}

fn const_display(value: &ConstValue, ty: &JType) -> Option<String> {
    match ty {
        JType::Boolean => {
            let value = const_to_i32_inner(value)? != 0;
            Some(if value { "true" } else { "false" }.to_string())
        }
        JType::Char => {
            let value = const_to_i32_inner(value)? as u32;
            Some(char::from_u32(value).unwrap_or('\u{FFFD}').to_string())
        }
        JType::Byte | JType::Short | JType::Int => Some(const_to_i32_inner(value)?.to_string()),
        JType::Long => Some(const_to_i64(value)?.to_string()),
        JType::Float => Some(format_java_f32(const_to_f32(value)?)),
        JType::Double => Some(format_java_f64(const_to_f64(value)?)),
        JType::Object(name) if name == "java/lang/String" => match value {
            ConstValue::String(value) => Some(value.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn format_java_f32(value: f32) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let scientific = format!("{:e}", value);
    format_java_shortest(&scientific)
}

fn format_java_f64(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let scientific = format!("{:e}", value);
    format_java_shortest(&scientific)
}

fn format_java_shortest(scientific: &str) -> String {
    let (negative, rest) = match scientific.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, scientific),
    };
    let Some((mantissa, exponent)) = rest.split_once('e') else {
        return scientific.to_string();
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return scientific.to_string();
    };
    let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
    if digits.is_empty() {
        return scientific.to_string();
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if (-3..=6).contains(&exponent) {
        if exponent >= 0 {
            let integer_len = exponent as usize + 1;
            if digits.len() <= integer_len {
                out.push_str(&digits);
                for _ in 0..(integer_len - digits.len()) {
                    out.push('0');
                }
                out.push_str(".0");
            } else {
                out.push_str(&digits[..integer_len]);
                out.push('.');
                out.push_str(&digits[integer_len..]);
            }
        } else {
            out.push_str("0.");
            for _ in 0..((-exponent - 1) as usize) {
                out.push('0');
            }
            out.push_str(&digits);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        if digits.len() > 1 {
            out.push_str(&digits[1..]);
        } else {
            out.push('0');
        }
        out.push('E');
        out.push_str(&exponent.to_string());
    }
    out
}

fn numeric_promote(left: &JType, right: &JType) -> JType {
    if *left == JType::Double || *right == JType::Double {
        JType::Double
    } else if *left == JType::Float || *right == JType::Float {
        JType::Float
    } else if *left == JType::Long || *right == JType::Long {
        JType::Long
    } else {
        JType::Int
    }
}

fn binary_opcode(op: BinOp, ty: &JType) -> u8 {
    let base = match ty {
        JType::Long => 1,
        JType::Float => 2,
        JType::Double => 3,
        _ => 0,
    };
    // iadd=0x60, ladd=0x61, fadd=0x62, dadd=0x63; sub=0x64...
    0x60 + base
        + match op {
            BinOp::Add => 0x00,
            BinOp::Sub => 0x04,
            BinOp::Mul => 0x08,
            BinOp::Div => 0x0c,
            BinOp::Rem => 0x10,
            BinOp::And => 0x1e,
            BinOp::Or => 0x20,
            BinOp::Xor => 0x22,
            BinOp::Shl => 0x18,
            BinOp::Shr => 0x1a,
            BinOp::Ushr => 0x1c,
            _ => 0x00,
        }
}

fn assign_to_binop(op: AssignOp) -> BinOp {
    match op {
        AssignOp::AddAssign => BinOp::Add,
        AssignOp::SubAssign => BinOp::Sub,
        AssignOp::MulAssign => BinOp::Mul,
        AssignOp::DivAssign => BinOp::Div,
        AssignOp::RemAssign => BinOp::Rem,
        AssignOp::AndAssign => BinOp::And,
        AssignOp::OrAssign => BinOp::Or,
        AssignOp::XorAssign => BinOp::Xor,
        AssignOp::ShlAssign => BinOp::Shl,
        AssignOp::ShrAssign => BinOp::Shr,
        AssignOp::UshrAssign => BinOp::Ushr,
        AssignOp::Assign => BinOp::Add,
    }
}

fn single_branch_opcode(op: BinOp, jump_on_true: bool) -> u8 {
    match (op, jump_on_true) {
        (BinOp::Eq, true) | (BinOp::Ne, false) => 0x99, // ifeq
        (BinOp::Ne, true) | (BinOp::Eq, false) => 0x9a, // ifne
        (BinOp::Lt, true) | (BinOp::Ge, false) => 0x9b, // iflt
        (BinOp::Ge, true) | (BinOp::Lt, false) => 0x9c, // ifge
        (BinOp::Gt, true) | (BinOp::Le, false) => 0x9d, // ifgt
        (BinOp::Le, true) | (BinOp::Gt, false) => 0x9e, // less-or-equal branch
        _ => 0x99,
    }
}

fn swap_comparison(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        other => other,
    }
}

fn return_opcode(ty: &JType) -> u8 {
    if ty.is_int_like() || *ty == JType::Boolean {
        0xac
    } else if *ty == JType::Long {
        0xad
    } else if *ty == JType::Float {
        0xae
    } else if *ty == JType::Double {
        0xaf
    } else if *ty == JType::Void {
        0xb1
    } else {
        0xb0
    }
}

fn array_load_opcode(element: &JType) -> u8 {
    match element {
        JType::Boolean | JType::Byte => 0x33,
        JType::Char => 0x34,
        JType::Short => 0x35,
        JType::Int => 0x2e,
        JType::Long => 0x2f,
        JType::Float => 0x30,
        JType::Double => 0x31,
        _ => 0x32,
    }
}

fn array_store_opcode(element: &JType) -> u8 {
    match element {
        JType::Boolean | JType::Byte => 0x54,
        JType::Char => 0x55,
        JType::Short => 0x56,
        JType::Int => 0x4f,
        JType::Long => 0x50,
        JType::Float => 0x51,
        JType::Double => 0x52,
        _ => 0x53,
    }
}

fn builtin_print_stream(name: &str, args: &[JType]) -> Option<MethodInfo> {
    if !matches!(name, "println" | "print") {
        return None;
    }
    let descriptor = if args.is_empty() {
        if name == "println" {
            "()V".to_string()
        } else {
            return None;
        }
    } else {
        let arg = &args[0];
        let param = match arg {
            JType::Boolean => "(Z)V",
            JType::Byte | JType::Short | JType::Int => "(I)V",
            JType::Char => "(C)V",
            JType::Long => "(J)V",
            JType::Float => "(F)V",
            JType::Double => "(D)V",
            JType::Object(name) if name == "java/lang/String" => "(Ljava/lang/String;)V",
            JType::Array(element) if **element == JType::Char => "([C)V",
            _ => "(Ljava/lang/Object;)V",
        };
        param.to_string()
    };
    Some(MethodInfo {
        owner: "java/io/PrintStream".into(),
        name: name.into(),
        descriptor,
        flags: 0,
        return_ty: JType::Void,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}

fn builtin_string_method(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let (descriptor, return_ty) = match (name, args.len()) {
        ("length", 0) => ("()I", JType::Int),
        ("charAt", 1) => ("(I)C", JType::Char),
        ("isEmpty", 0) => ("()Z", JType::Boolean),
        ("equals", 1) => ("(Ljava/lang/Object;)Z", JType::Boolean),
        ("equalsIgnoreCase", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("contains", 1) => ("(Ljava/lang/CharSequence;)Z", JType::Boolean),
        ("startsWith", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("endsWith", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("toUpperCase", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("toLowerCase", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("trim", 0) | ("strip", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("toString", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("substring", 1) => (
            "(I)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("substring", 2) => (
            "(II)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("concat", 1) => (
            "(Ljava/lang/String;)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/String".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}

fn builtin_any_object_method(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let (descriptor, return_ty) = match (name, args.len()) {
        ("toString", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("hashCode", 0) => ("()I", JType::Int),
        ("equals", 1) => ("(Ljava/lang/Object;)Z", JType::Boolean),
        ("getClass", 0) => (
            "()Ljava/lang/Class;",
            JType::Object("java/lang/Class".into()),
        ),
        ("clone", 0) => (
            "()Ljava/lang/Object;",
            JType::Object("java/lang/Object".into()),
        ),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/Object".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}

fn builtin_object_method(name: &str, descriptor: &str) -> MethodInfo {
    MethodInfo {
        owner: "java/lang/Object".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty: if name == "toString" {
            JType::Object("java/lang/String".into())
        } else {
            JType::Boolean
        },
        params: Vec::new(),
        varargs_generic: false,
        is_constructor: false,
    }
}

fn builtin_math(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let first = args.first()?;
    let (descriptor, return_ty) = match (name, first) {
        ("abs", JType::Long) => ("(J)J", JType::Long),
        ("abs", JType::Float) => ("(F)F", JType::Float),
        ("abs", JType::Double) => ("(D)D", JType::Double),
        ("abs", _) => ("(I)I", JType::Int),
        ("max" | "min", JType::Long) if args.len() == 2 => ("(JJ)J", JType::Long),
        ("max" | "min", JType::Float) if args.len() == 2 => ("(FF)F", JType::Float),
        ("max" | "min", JType::Double) if args.len() == 2 => ("(DD)D", JType::Double),
        ("max" | "min", _) if args.len() == 2 => ("(II)I", JType::Int),
        ("sqrt", _) => ("(D)D", JType::Double),
        ("pow", _) if args.len() == 2 => ("(DD)D", JType::Double),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/Math".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: ACC_STATIC,
        return_ty,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}

pub(crate) fn compile_switch_maps_method(
    class: &ClassDecl,
    pool: &mut ConstantPool,
) -> CompiledMethod {
    let mut code: Vec<u8> = Vec::new();
    let mut line_table: Vec<(u16, u16)> = Vec::new();
    let mut last_line: Option<u32> = None;
    let mut exception_table: Vec<(u16, u16, u16, u16)> = Vec::new();
    let mut frames: Vec<StackMapFrame> = Vec::new();
    let mut has_constants = false;
    for map in class.enum_switch_maps.iter().rev() {
        if last_line != Some(map.line) {
            line_table.push((code.len() as u16, map.line.min(u32::from(u16::MAX)) as u16));
            last_line = Some(map.line);
        }
        let values_desc = format!("()[L{};", map.enum_name);
        let values_index = pool.methodref(&map.enum_name, "values", &values_desc);
        code.push(0xb8);
        code.extend_from_slice(&values_index.to_be_bytes());
        code.push(0xbe); // arraylength
        code.push(0xbc);
        code.push(0x0a); // newarray int
        let field_index = pool.fieldref(&class.internal_name, &map.field_name, "[I");
        code.push(0xb3);
        code.extend_from_slice(&field_index.to_be_bytes());
        for (constant, mapped) in &map.constants {
            has_constants = true;
            let try_start = code.len() as u16;
            code.push(0xb2);
            code.extend_from_slice(&field_index.to_be_bytes());
            let constant_desc = format!("L{};", map.enum_name);
            let constant_index = pool.fieldref(&map.enum_name, constant, &constant_desc);
            code.push(0xb2);
            code.extend_from_slice(&constant_index.to_be_bytes());
            let ordinal_index = pool.methodref(&map.enum_name, "ordinal", "()I");
            code.push(0xb6);
            code.extend_from_slice(&ordinal_index.to_be_bytes());
            emit_switch_map_int(pool, &mut code, *mapped);
            code.push(0x4f); // iastore
            let try_end = code.len() as u16;
            let goto_pc = code.len();
            code.push(0xa7);
            code.extend_from_slice(&[0, 0]);
            let handler_pc = code.len() as u16;
            code.push(0x4b); // astore_0
            let skip_pc = code.len();
            let relative = (skip_pc as i32 - goto_pc as i32) as i16;
            let rel_bytes = relative.to_be_bytes();
            code[goto_pc + 1] = rel_bytes[0];
            code[goto_pc + 2] = rel_bytes[1];
            let catch_index = pool.class("java/lang/NoSuchFieldError");
            exception_table.push((try_start, try_end, handler_pc, catch_index));
            frames.push(StackMapFrame {
                offset: handler_pc,
                locals: Vec::new(),
                stack: alloc::vec![VType::Object("java/lang/NoSuchFieldError".into())],
            });
            frames.push(StackMapFrame {
                offset: skip_pc as u16,
                locals: Vec::new(),
                stack: Vec::new(),
            });
        }
    }
    code.push(0xb1); // return
    CompiledMethod {
        name: "<clinit>".into(),
        descriptor: "()V".into(),
        flags: ACC_STATIC,
        max_stack: if has_constants { 3 } else { 1 },
        max_locals: if has_constants { 1 } else { 0 },
        code,
        line_table,
        local_vars: Vec::new(),
        frames,
        param_names: Vec::new(),
        initial_locals: Vec::new(),
        signature: None,
        throws: Vec::new(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        param_synthetic: Vec::new(),
        param_synthetic_flags: Vec::new(),
        param_flags: Vec::new(),
        param_annotations: Vec::new(),
        param_invisible_annotations: Vec::new(),
        exception_table,
    }
}

fn emit_switch_map_int(pool: &mut ConstantPool, code: &mut Vec<u8>, value: i32) {
    match value {
        -1 => code.push(0x02),
        0..=5 => code.push(0x03 + value as u8),
        -128..=127 => {
            code.push(0x10);
            code.push(value as i8 as u8);
        }
        -32768..=32767 => {
            code.push(0x11);
            code.extend_from_slice(&(value as i16).to_be_bytes());
        }
        _ => {
            let index = pool.integer(value);
            if index <= u8::MAX as u16 {
                code.push(0x12);
                code.push(index as u8);
            } else {
                code.push(0x13);
                code.extend_from_slice(&index.to_be_bytes());
            }
        }
    }
}
