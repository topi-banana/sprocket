use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::model::{
    ACC_STATIC, AssignOp, BinOp, Block, ClassDecl, ConstValue, Expr, InitItem, JType, MethodDecl,
    Stmt, UnaryOp, jtype_from_descriptor, jtypes_from_descriptor, resolve_type_name,
};
use crate::pool::ConstantPool;
use crate::program::{FieldInfo, MethodInfo, Program, is_subtype, simple_assignable};

/// Verification type used for stack maps and stack tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VType {
    Top,
    Int,
    Float,
    Double,
    Long,
    Null,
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

#[derive(Debug, Clone)]
pub(crate) struct BootstrapMethod {
    pub recipe: String,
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
    pub exception_table: Vec<(u16, u16, u16, u16)>,
}

#[derive(Debug, Clone)]
struct LocalVarInfo {
    name: String,
    ty: JType,
    slot: u16,
    start: u32,
    end: Option<u32>,
}

#[derive(Debug, Clone)]
struct LabelInfo {
    offset: Option<u32>,
    frame_stack: Option<Vec<VType>>,
    expected_stack: Option<Vec<VType>>,
    referenced: bool,
}

#[derive(Debug, Clone)]
struct Fixup {
    position: usize,
    branch_pc: u32,
    label: usize,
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
}

#[derive(Debug, Clone)]
struct PendingHandler {
    start: usize,
    end: usize,
    handler: usize,
    catch_index: u16,
}

fn external_method_info(
    owner: &str,
    name: &str,
    arg_types: &[JType],
    force_static: bool,
) -> Option<MethodInfo> {
    let descriptor_args: String = arg_types.iter().map(JType::descriptor).collect();
    let sig = if let Some(sig) = crate::jdk_lookup::find_method_exact(owner, name, &descriptor_args)
    {
        sig
    } else if let Some(sig) = crate::jdk_lookup::methods_named(owner, name).find(|sig| {
        let params = jtypes_from_descriptor(sig.params);
        params.len() == arg_types.len()
            && params
                .iter()
                .zip(arg_types)
                .all(|(param, arg)| simple_assignable(arg, param))
    }) {
        sig
    } else if let Some(sig) = crate::jdk_lookup::methods_named(owner, name)
        .find(|sig| jtypes_from_descriptor(sig.params).len() == arg_types.len())
    {
        sig
    } else {
        let mut candidates = crate::jdk_lookup::methods_named(owner, name).filter(|sig| {
            let params = jtypes_from_descriptor(sig.params);
            !params.is_empty()
                && matches!(params.last(), Some(JType::Array(_)))
                && params.len() - 1 <= arg_types.len()
        });
        let first = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        first
    };
    let params = jtypes_from_descriptor(sig.params);
    let return_ty = jtype_from_descriptor(sig.ret);
    let mut flags = 0u16;
    if matches!(params.last(), Some(JType::Array(_))) && params.len() != arg_types.len() {
        flags |= crate::model::ACC_VARARGS;
    }
    if sig.is_interface {
        flags |= crate::model::ACC_INTERFACE;
    }
    if force_static {
        flags |= ACC_STATIC;
    }
    Some(MethodInfo {
        owner: owner.to_string(),
        name: name.to_string(),
        descriptor: format!("({}){}", sig.params, sig.ret),
        flags,
        return_ty,
        params,
        is_constructor: false,
    })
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

fn external_field_info(owner: &str, name: &str, is_static: bool) -> Option<FieldInfo> {
    if let Some((ty, constant)) = jdk_constant_field(owner, name) {
        return Some(FieldInfo {
            owner: owner.to_string(),
            name: name.to_string(),
            ty,
            flags: ACC_STATIC | 0x0010,
            constant: Some(constant),
        });
    }
    let sig = crate::jdk_lookup::find_field(owner, name)?;
    Some(FieldInfo {
        owner: owner.to_string(),
        name: name.to_string(),
        ty: jtype_from_descriptor(sig.desc),
        flags: if is_static { ACC_STATIC } else { 0 },
        constant: None,
    })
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
    locals: Vec<LocalVarInfo>,
    scopes: Vec<Vec<usize>>,
    stack: Vec<VType>,
    stack_height: u16,
    max_stack: u16,
    max_locals: u16,
    reachable: bool,
    loops: Vec<LoopContext>,
    local_visibility_floor: usize,
    pending_handlers: Vec<PendingHandler>,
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
            locals: Vec::new(),
            scopes: Vec::new(),
            stack: Vec::new(),
            stack_height: 0,
            max_stack: 0,
            max_locals: 0,
            reachable: true,
            loops: Vec::new(),
            local_visibility_floor: 0,
            pending_handlers: Vec::new(),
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
        if let Some(line) = self.pending_line.take()
            && self.last_line != Some(line)
        {
            self.lines.push((self.code.len() as u32, line));
            self.last_line = Some(line);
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
            referenced: false,
        });
        id
    }

    fn reference_label(&mut self, label: usize, stack: Vec<VType>) {
        let info = &mut self.labels[label];
        info.referenced = true;
        if info.offset.is_some() {
            if info.frame_stack.is_none() {
                info.frame_stack = Some(stack);
            }
        } else if info.expected_stack.is_none() {
            info.expected_stack = Some(stack);
        }
    }

    fn place_label(&mut self, label: usize) {
        let pc = self.code.len() as u32;
        let expected = self.labels[label].expected_stack.clone();
        let stack = expected.unwrap_or_else(|| self.stack.clone());
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.frame_stack = Some(stack.clone());
        self.stack = stack;
        self.reachable = true;
        self.sync_stack_height();
    }

    fn place_handler_label(&mut self, label: usize, stack: Vec<VType>) {
        let pc = self.code.len() as u32;
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.referenced = true;
        info.frame_stack = Some(stack.clone());
        info.expected_stack = Some(stack.clone());
        self.stack = stack;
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
        });
    }

    fn emit_goto(&mut self, label: usize) {
        self.emit_branch(0xa7, label);
        self.reachable = false;
    }

    // ------------------------------------------------------------------
    // Line number and local variable helpers
    // ------------------------------------------------------------------

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            let pc = self.code.len() as u32;
            for index in scope {
                if let Some(local) = self.locals.get_mut(index) {
                    local.end = Some(pc);
                }
            }
        }
    }

    fn allocate_slot(&mut self, size: u16) -> u16 {
        let mut slot = 0u16;
        loop {
            let mut conflict = false;
            for local in &self.locals {
                if local.end.is_some() {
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
        self.locals.push(LocalVarInfo {
            name: name.to_string(),
            ty,
            slot,
            start,
            end: None,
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
        self.push_scope();
        let is_static = self.method.flags & ACC_STATIC != 0;
        let mut next_slot = 0u16;
        if !is_static {
            let this_ty = JType::Object(self.class.internal_name.clone());
            self.declare_local("this", this_ty, next_slot, 0);
            next_slot += 1;
        }
        for param in &self.method.params {
            let size = param.ty.slots();
            self.declare_local(&param.name, param.ty.clone(), next_slot, 0);
            next_slot += size;
        }
        self.max_locals = next_slot;
        if let Some(bridge) = self.method.bridge.clone() {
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

    fn emit_enum_synthetic(&mut self, kind: u8) {
        let class_name = self.class.internal_name.clone();
        let array_descriptor = format!("[L{class_name};");
        self.set_line(self.class.line);
        match kind {
            1 => {
                let field = self
                    .pool
                    .fieldref(&class_name, "$VALUES", &array_descriptor);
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

    fn emit_bridge(&mut self, bridge: &crate::model::BridgeInfo) {
        self.set_line(self.class.line);
        self.emit_op(0x2a);
        self.push_stack(VType::Object(self.class.internal_name.clone()));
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
        let owner = match ty {
            JType::Object(name) => name.clone(),
            other => other.descriptor(),
        };
        let interface_owner = self
            .program
            .class_by_internal(&owner)
            .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
            || external_method_info(&owner, "close", &[], false)
                .is_some_and(|info| info.flags & crate::model::ACC_INTERFACE != 0);
        self.emit_load(ty, slot);
        self.pop_stack();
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

    fn emit_twr(&mut self, resources: &[crate::model::ResourceDecl], body: &Block) {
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
        let start_label = self.new_label();
        let end_try_label = self.new_label();
        let end_label = self.new_label();
        self.place_label(start_label);
        if resources.len() > 1 {
            self.emit_twr(&resources[1..], body);
        } else {
            self.emit_block(body);
        }
        self.place_label(end_try_label);
        if self.reachable {
            self.set_line(body.closing_line);
            if needs_null_check {
                self.emit_load(&ty, resource_slot);
                self.pop_stack();
                self.emit_branch(0xc6, end_label);
            }
            self.emit_resource_close(&ty, resource_slot);
            self.emit_goto(end_label);
        }
        let throwable_ty = JType::Object("java/lang/Throwable".into());
        let primary_handler = self.new_label();
        if !self.labels[primary_handler].referenced {
            self.place_handler_label(
                primary_handler,
                alloc::vec![VType::Object("java/lang/Throwable".into())],
            );
            let throwable_class = self.pool.class("java/lang/Throwable");
            self.set_line(resource.line);
            self.push_scope();
            let primary_slot = self.allocate_slot(1);
            self.emit_store(&throwable_ty, primary_slot);
            let start_pc = self.code.len() as u32;
            self.declare_local("", throwable_ty.clone(), primary_slot, start_pc);
            let rethrow_label = self.new_label();
            if needs_null_check {
                self.emit_load(&ty, resource_slot);
                self.pop_stack();
                self.emit_branch(0xc6, rethrow_label);
            }
            let close_start = self.new_label();
            self.place_label(close_start);
            self.emit_resource_close(&ty, resource_slot);
            let close_end = self.new_label();
            self.place_label(close_end);
            self.emit_goto(rethrow_label);
            let suppressed_handler = self.new_label();
            self.place_handler_label(
                suppressed_handler,
                alloc::vec![VType::Object("java/lang/Throwable".into())],
            );
            let suppressed_slot = {
                self.push_scope();
                let slot = self.allocate_slot(1);
                self.emit_store(&throwable_ty, slot);
                let start_pc = self.code.len() as u32;
                self.declare_local("", throwable_ty.clone(), slot, start_pc);
                slot
            };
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
            self.pending_handlers.push(PendingHandler {
                start: start_label,
                end: end_try_label,
                handler: primary_handler,
                catch_index: throwable_class,
            });
            self.pending_handlers.push(PendingHandler {
                start: close_start,
                end: close_end,
                handler: suppressed_handler,
                catch_index: throwable_class,
            });
        }
        self.pop_scope();
        self.place_label(end_label);
    }

    fn emit_constructor(&mut self) {
        let body = self.method.body.clone().unwrap_or(Block {
            statements: Vec::new(),
            closing_line: self.method.line,
        });
        let mut statements = body.statements.clone();
        let mut explicit_call_emitted = false;
        let mut skip_first_statement = false;
        if let Some(first) = statements.first()
            && let Some((is_this, args)) = constructor_call(first)
        {
            if !is_this && self.class.outer_field.is_some() {
                self.emit_outer_prologue();
            }
            // Emit explicit super(...) / this(...) at the call line.
            self.set_line(first_line(first));
            self.emit_op(0x2a); // aload_0
            self.push_stack(VType::Object(self.class.internal_name.clone()));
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
                let current_outer = self
                    .program
                    .class_by_internal(&self.class.internal_name)
                    .filter(|class| class.outer_field.is_some())
                    .and_then(|class| class.outer.clone());
                if let Some(current_outer) = current_outer {
                    self.emit_load(&JType::Object(current_outer), 1);
                } else if let Some(outer) = &self.class.outer {
                    let _ = self.emit_enclosing_instance(outer);
                }
            }
            let method_info = self
                .program
                .resolve_constructor(&target_owner, &arg_types)
                .or_else(|| external_method_info(&target_owner, "<init>", &arg_types, false));
            let descriptor = method_info.as_ref().map_or_else(
                || make_ctor_descriptor(&arg_types),
                |info| info.descriptor.clone(),
            );
            let user_params = method_info.as_ref().map(|m| {
                if target_outer_ty.is_some() && !m.params.is_empty() {
                    &m.params[1..]
                } else {
                    &m.params[..]
                }
            });
            self.emit_arguments(args, user_params);
            let methodref = self.pool.methodref(&target_owner, "<init>", &descriptor);
            for _ in 0..=arg_types.len() {
                self.pop_stack();
            }
            self.emit_u2(0xb7, methodref);
            explicit_call_emitted = true;
            skip_first_statement = true;
            if is_this {
                // this(...) replaces field initialization.
                self.emit_constructor_body(&statements[1..], body.closing_line);
                return;
            }
        }
        if !explicit_call_emitted {
            if self.class.outer_field.is_some() {
                self.emit_outer_prologue();
            }
            self.set_line(self.method.line);
            if self.class.flags & crate::model::ACC_ENUM != 0 {
                self.emit_op(0x2a); // aload_0
                self.push_stack(VType::Object(self.class.internal_name.clone()));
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
                self.push_stack(VType::Object(self.class.internal_name.clone()));
                let super_outer_ty = self
                    .program
                    .class_by_internal(&self.class.super_name)
                    .and_then(|class| class.outer_field.as_ref().and_then(|_| class.outer.clone()));
                if let Some(super_outer) = super_outer_ty {
                    let current_outer = self
                        .program
                        .class_by_internal(&self.class.internal_name)
                        .filter(|class| class.outer_field.is_some())
                        .and_then(|class| class.outer.clone());
                    if let Some(current_outer) = current_outer {
                        self.emit_load(&JType::Object(current_outer), 1);
                    } else if let Some(outer) = &self.class.outer {
                        let _ = self.emit_enclosing_instance(outer);
                    }
                    let descriptor = self
                        .program
                        .resolve_constructor(&self.class.super_name, &[JType::Object(super_outer)])
                        .map_or_else(
                            || format!("(L{};)V", self.class.super_name),
                            |info| info.descriptor,
                        );
                    let methodref =
                        self.pool
                            .methodref(&self.class.super_name, "<init>", &descriptor);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_u2(0xb7, methodref);
                } else {
                    self.emit_arguments(&[], None);
                    let methodref = self.pool.methodref(&self.class.super_name, "<init>", "()V");
                    self.pop_stack();
                    self.emit_u2(0xb7, methodref);
                }
            }
        }
        // Instance field initializers and initializer blocks are not in the
        // constructor parameter scope.
        let previous_floor = self.local_visibility_floor;
        self.local_visibility_floor = self.locals.len();
        for item in &self.class.instance_init {
            self.emit_init_item(item, false);
        }
        self.local_visibility_floor = previous_floor;
        if skip_first_statement {
            statements.remove(0);
        }
        self.emit_constructor_body(&statements, body.closing_line);
    }

    fn emit_constructor_body(&mut self, statements: &[Stmt], closing_line: u32) {
        self.emit_statements_no_scope(statements);
        if self.reachable {
            if !self.method.synthetic_default || self.class.outer_field.is_some() {
                self.set_line(closing_line);
            }
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }

    fn emit_clinit(&mut self) {
        if self.class.has_assertions {
            self.set_line(self.class.line);
            let class_index = self.pool.class(&self.class.internal_name);
            self.emit_ldc(class_index);
            self.push_stack(VType::Object("java/lang/Class".into()));
            let desired = self
                .pool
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
            let field = self
                .pool
                .fieldref(&self.class.internal_name, "$assertionsDisabled", "Z");
            self.pop_stack();
            self.emit_u2(0xb3, field);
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
                let user_params = ctor.as_ref().map(|info| {
                    if info.params.len() >= 2 {
                        &info.params[2..]
                    } else {
                        &info.params[..]
                    }
                });
                self.emit_arguments(&constant.args, user_params);
                let methodref = self.pool.methodref(&class_name, "<init>", &descriptor);
                for _ in 0..=arg_types.len() {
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
            self.set_line(self.class.line);
            let values =
                self.pool
                    .methodref(&class_name, "$values", &format!("(){array_descriptor}"));
            self.emit_u2(0xb8, values);
            self.push_stack(VType::Object(array_descriptor.clone()));
            let field = self
                .pool
                .fieldref(&class_name, "$VALUES", &array_descriptor);
            self.pop_stack();
            self.emit_u2(0xb3, field);
        }
        if self.reachable {
            let end_line =
                self.class
                    .static_init
                    .last()
                    .map_or(self.class.line, |item| match item {
                        InitItem::Field { line, .. } => *line,
                        InitItem::Block(block) => block.closing_line,
                    });
            self.set_line(end_line);
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }

    fn emit_init_item(&mut self, item: &InitItem, is_static: bool) {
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
                    self.push_stack(VType::Object(self.class.internal_name.clone()));
                }
                self.emit_expr_as(expr, ty);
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
        for fixup in &self.fixups {
            let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
            let offset = (target - fixup.branch_pc as i32) as i16;
            let bytes = offset.to_be_bytes();
            self.code[fixup.position] = bytes[0];
            self.code[fixup.position + 1] = bytes[1];
        }
        for fixup in &self.switch_fixups {
            let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
            let offset = target - fixup.switch_pc as i32;
            let bytes = offset.to_be_bytes();
            self.code[fixup.position..fixup.position + 4].copy_from_slice(&bytes);
        }
        // Build stack map frames from referenced labels.
        let mut frame_labels: Vec<(u32, Vec<VType>, Vec<VType>)> = Vec::new();
        for label in &self.labels {
            if !label.referenced {
                continue;
            }
            let Some(offset) = label.offset else {
                continue;
            };
            let stack = label.frame_stack.clone().unwrap_or_default();
            let locals = self.frame_locals_at(offset);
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
            initial_locals.push(VType::Object(self.class.internal_name.clone()));
        }
        for param in &self.method.params {
            initial_locals.push(VType::from_jtype(&param.ty));
        }
        let code_len_u16 = self.code.len() as u16;
        let exception_table: Vec<(u16, u16, u16, u16)> = self
            .pending_handlers
            .iter()
            .map(|handler| {
                let start = self.labels[handler.start].offset.unwrap_or(0) as u16;
                let end = self.labels[handler.end]
                    .offset
                    .unwrap_or(code_len_u16 as u32) as u16;
                let target = self.labels[handler.handler].offset.unwrap_or(0) as u16;
                (start, end, target, handler.catch_index)
            })
            .collect();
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
            exception_table,
        }
    }

    fn frame_locals_at(&self, pc: u32) -> Vec<VType> {
        let mut entries: Vec<&LocalVarInfo> = self
            .locals
            .iter()
            .filter(|local| {
                let end = local.end.unwrap_or(u32::MAX);
                local.start <= pc && pc < end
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
            result.push(VType::from_jtype(&local.ty));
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
        None
    }

    fn lookup_field_in_current(&self, name: &str) -> Option<FieldInfo> {
        if let Some(field) = self.program.resolve_field(&self.class.internal_name, name) {
            return Some(field);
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
            if let Some(field) = self.program.resolve_field(&outer, name) {
                return Some(field);
            }
            class_name = outer;
        }
        self.lookup_static_import_field(name)
            .map(|(field, _)| field)
    }

    fn lookup_static_import_field(&self, name: &str) -> Option<(FieldInfo, String)> {
        if let Some(owner) = self.class.static_imports.get(name) {
            if let Some(field) = external_field_info(owner, name, true)
                .or_else(|| self.program.resolve_field(owner, name))
            {
                return Some((field, owner.clone()));
            }
        }
        for owner in &self.class.static_wildcard_imports {
            if let Some(field) = external_field_info(owner, name, true)
                .or_else(|| self.program.resolve_field(owner, name))
            {
                return Some((field, owner.clone()));
            }
        }
        None
    }

    fn lookup_field_chain(&self, name: &str) -> Option<(FieldInfo, Vec<String>)> {
        if let Some(field) = self.program.resolve_field(&self.class.internal_name, name) {
            return Some((field, Vec::new()));
        }
        let mut class_name = self.class.internal_name.clone();
        let mut chain: Vec<String> = Vec::new();
        let mut guard = 0;
        while guard < 32 {
            guard += 1;
            let class = self.program.class_by_internal(&class_name)?;
            let outer = class.outer.clone()?;
            chain.push(outer.clone());
            if let Some(field) = self.program.resolve_field(&outer, name) {
                return Some((field, chain));
            }
            class_name = outer;
        }
        None
    }

    fn emit_outer_prologue(&mut self) {
        let Some(outer) = self.class.outer.clone() else {
            return;
        };
        let Some(outer_field) = self.class.outer_field.clone() else {
            return;
        };
        self.set_line(self.method.line);
        if self.class.needs_outer_field {
            self.emit_op(0x2a);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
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
        self.emit_op(0x2a);
        self.push_stack(VType::Object(self.class.internal_name.clone()));
        let mut current = self.class.internal_name.clone();
        for target in chain {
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

    fn emit_enclosing_instance(&mut self, target_outer: &str) -> bool {
        if self.class.internal_name == target_outer {
            self.emit_op(0x2a);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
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
            if let Some(field) = self.program.resolve_field(&class, name) {
                return Some(field);
            }
            if let Some(field) = external_field_info(&class, name, true) {
                return Some(field);
            }
            return None;
        }
        let receiver_ty = self.expr_type(receiver);
        match receiver_ty {
            JType::Object(class) => self
                .program
                .resolve_field(&class, name)
                .or_else(|| external_field_info(&class, name, false)),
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
                if let Some(class) = self.receiver_class_name(receiver) {
                    class
                } else {
                    match self.expr_type(receiver) {
                        JType::Object(class) => {
                            if info.owner == "java/lang/Object" {
                                "java/lang/Object".into()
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
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return field.ty;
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
                    return field.ty;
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
                            numeric_promote(&left, &right)
                        }
                    }
                    BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        numeric_promote(&left, &right)
                    }
                    BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
                        if left == JType::Long {
                            JType::Long
                        } else {
                            JType::Int
                        }
                    }
                    BinOp::And | BinOp::Or | BinOp::Xor => {
                        if left == JType::Boolean && right == JType::Boolean {
                            JType::Boolean
                        } else {
                            numeric_promote(&left, &right)
                        }
                    }
                }
            }
            Expr::Assign { lhs, .. } => self.lvalue_type(lhs),
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => {
                let then_ty = self.expr_type(then_expr);
                let else_ty = self.expr_type(else_expr);
                if then_ty == else_ty {
                    return then_ty;
                }
                if then_ty == JType::Null {
                    return else_ty;
                }
                if else_ty == JType::Null {
                    return then_ty;
                }
                if is_string(&then_ty) || is_string(&else_ty) {
                    return JType::Object("java/lang/String".into());
                }
                numeric_promote(&then_ty, &else_ty)
            }
            Expr::Cast { ty, .. } => ty.clone(),
            Expr::Call { callee, args, .. } => {
                if let Expr::Super(_) | Expr::This(_) = callee.as_ref() {
                    return JType::Void;
                }
                if let Some((info, _)) = self.resolve_call(callee, args) {
                    info.return_ty
                } else {
                    JType::Object("java/lang/Object".into())
                }
            }
        }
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
                let mut owners = Vec::new();
                if let Some(owner) = self.class.static_imports.get(name) {
                    owners.push(owner.clone());
                }
                owners.extend(self.class.static_wildcard_imports.iter().cloned());
                for owner in owners {
                    if let Some(mut info) = self.program.resolve_method(&owner, name, &arg_types) {
                        info.flags |= ACC_STATIC;
                        return Some((info, CallKind::Static));
                    }
                    if let Some(info) = external_method_info(&owner, name, &arg_types, true) {
                        return Some((info, CallKind::Static));
                    }
                }
                None
            }
            Expr::Field { receiver, name, .. } => {
                if let Expr::QualifiedSuper(target_name, _) = receiver.as_ref() {
                    let class = self
                        .class_internal_for_name(target_name)
                        .unwrap_or_else(|| self.class.super_name.clone());
                    if let Some(info) = self.program.resolve_method(&class, name, &arg_types) {
                        return Some((info, CallKind::Special));
                    }
                    if let Some(info) = external_method_info(&class, name, &arg_types, false) {
                        return Some((info, CallKind::Special));
                    }
                    return None;
                }
                if let Some(class) = self.receiver_class_name(receiver) {
                    if class == "java/lang/Math" {
                        return builtin_math(name, &arg_types).map(|info| (info, CallKind::Static));
                    }
                    if let Some(info) = self.program.resolve_method(&class, name, &arg_types) {
                        let kind = if info.flags & ACC_STATIC != 0 {
                            CallKind::Static
                        } else {
                            CallKind::Virtual
                        };
                        return Some((info, kind));
                    }
                    if let Some(info) = external_method_info(&class, name, &arg_types, true) {
                        return Some((info, CallKind::Static));
                    }
                    return None;
                }
                if matches!(receiver.as_ref(), Expr::Super(_)) {
                    if let Some(info) =
                        self.program
                            .resolve_method(&self.class.super_name, name, &arg_types)
                    {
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
                                    return_ty: JType::Object("java/lang/Object".into()),
                                    params: Vec::new(),
                                    is_constructor: false,
                                },
                                CallKind::Virtual,
                            ));
                        }
                        None
                    }
                    JType::Object(class) => {
                        if class == "java/lang/String" || class == "String" {
                            return builtin_string_method(name, &arg_types)
                                .map(|info| (info, CallKind::Virtual));
                        }
                        if class == "java/io/PrintStream" {
                            return builtin_print_stream(name, &arg_types)
                                .map(|info| (info, CallKind::Virtual));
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
                        if let Some(info) = self.program.resolve_method(&class, name, &arg_types) {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else if info.flags & 0x0002 != 0 {
                                CallKind::Special
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        if let Some(info) = external_method_info(&class, name, &arg_types, false) {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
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

    fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
        match expr {
            Expr::IntLit(value, _) => Some(i64::from(*value)),
            Expr::LongLit(value, _) => Some(*value),
            Expr::CharLit(value, _) => Some(i64::from(*value)),
            Expr::BoolLit(value, _) => Some(i64::from(*value)),
            Expr::Name(name, _) => {
                let field = self.lookup_field_in_current(name)?;
                if field.flags & 0x0010 == 0 {
                    return None;
                }
                match field.constant? {
                    ConstValue::Integer(value) => Some(i64::from(value)),
                    ConstValue::Long(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Field { receiver, name, .. } => {
                let field = self.resolve_field_expr(receiver, name)?;
                if field.flags & 0x0010 == 0 {
                    return None;
                }
                match field.constant? {
                    ConstValue::Integer(value) => Some(i64::from(value)),
                    ConstValue::Long(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Unary { op, expr, .. } => {
                let value = self.eval_const_int(expr)?;
                Some(match op {
                    UnaryOp::Plus => value,
                    UnaryOp::Minus => value.wrapping_neg(),
                    UnaryOp::BitNot => !value,
                    UnaryOp::Not => i64::from(value == 0),
                    _ => return None,
                })
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.eval_const_int(lhs)?;
                let right = self.eval_const_int(rhs)?;
                let value = match op {
                    BinOp::Add => left.wrapping_add(right),
                    BinOp::Sub => left.wrapping_sub(right),
                    BinOp::Mul => left.wrapping_mul(right),
                    BinOp::Div => left.checked_div(right)?,
                    BinOp::Rem => left.checked_rem(right)?,
                    BinOp::Shl => left.wrapping_shl(right as u32),
                    BinOp::Shr => left.wrapping_shr(right as u32),
                    BinOp::Ushr => ((left as u64).wrapping_shr(right as u32)) as i64,
                    BinOp::And => left & right,
                    BinOp::Or => left | right,
                    BinOp::Xor => left ^ right,
                    BinOp::Eq => i64::from(left == right),
                    BinOp::Ne => i64::from(left != right),
                    BinOp::Lt => i64::from(left < right),
                    BinOp::Le => i64::from(left <= right),
                    BinOp::Gt => i64::from(left > right),
                    BinOp::Ge => i64::from(left >= right),
                    BinOp::AndAnd => i64::from(left != 0 && right != 0),
                    BinOp::OrOr => i64::from(left != 0 || right != 0),
                };
                let ty = self.expr_type(expr);
                if ty.is_int_like() {
                    Some(i64::from(value as i32))
                } else {
                    Some(value)
                }
            }
            Expr::Cast { ty, expr, .. } => {
                let value = self.eval_const_int(expr)?;
                match ty {
                    JType::Byte => Some(i64::from(value as i8)),
                    JType::Short => Some(i64::from(value as i16)),
                    JType::Char => Some(i64::from(value as u16)),
                    JType::Int => Some(i64::from(value as i32)),
                    JType::Long => Some(value),
                    _ => None,
                }
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.eval_const_int(cond)? != 0 {
                    self.eval_const_int(then_expr)
                } else {
                    self.eval_const_int(else_expr)
                }
            }
            _ => None,
        }
    }

    fn eval_const_float(&self, expr: &Expr) -> Option<f64> {
        match expr {
            Expr::DoubleLit(bits, _) => Some(f64::from_bits(*bits)),
            Expr::FloatLit(bits, _) => Some(f64::from(f32::from_bits(*bits))),
            Expr::IntLit(value, _) => Some(f64::from(*value)),
            Expr::LongLit(value, _) => Some(*value as f64),
            Expr::CharLit(value, _) => Some(f64::from(*value)),
            Expr::Name(name, _) => {
                let field = self.lookup_field_in_current(name)?;
                match field.constant? {
                    ConstValue::Float(bits) => Some(f64::from(f32::from_bits(bits))),
                    ConstValue::Double(bits) => Some(f64::from_bits(bits)),
                    ConstValue::Integer(value) => Some(f64::from(value)),
                    ConstValue::Long(value) => Some(value as f64),
                    _ => None,
                }
            }
            Expr::Field { receiver, name, .. } => {
                let field = self.resolve_field_expr(receiver, name)?;
                match field.constant? {
                    ConstValue::Float(bits) => Some(f64::from(f32::from_bits(bits))),
                    ConstValue::Double(bits) => Some(f64::from_bits(bits)),
                    ConstValue::Integer(value) => Some(f64::from(value)),
                    ConstValue::Long(value) => Some(value as f64),
                    _ => None,
                }
            }
            Expr::Unary {
                op: UnaryOp::Minus,
                expr,
                ..
            } => Some(-self.eval_const_float(expr)?),
            Expr::Unary {
                op: UnaryOp::Plus,
                expr,
                ..
            } => self.eval_const_float(expr),
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.eval_const_float(lhs)?;
                let right = self.eval_const_float(rhs)?;
                Some(match op {
                    BinOp::Add => left + right,
                    BinOp::Sub => left - right,
                    BinOp::Mul => left * right,
                    BinOp::Div => left / right,
                    BinOp::Rem => left % right,
                    _ => return None,
                })
            }
            Expr::Cast { ty, expr, .. } => match ty {
                JType::Float => Some(f64::from(self.eval_const_float(expr)? as f32)),
                JType::Double => self.eval_const_float(expr),
                JType::Int => Some(f64::from(self.eval_const_int(expr)? as i32)),
                JType::Long => Some(self.eval_const_int(expr)? as f64),
                _ => None,
            },
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.eval_const_int(cond)? != 0 {
                    self.eval_const_float(then_expr)
                } else {
                    self.eval_const_float(else_expr)
                }
            }
            _ => None,
        }
    }

    fn eval_const_string(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::StringLit(value, _) => Some(value.clone()),
            Expr::Name(name, _) => {
                let field = self.lookup_field_in_current(name)?;
                match field.constant? {
                    ConstValue::String(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Field { receiver, name, .. } => {
                let field = self.resolve_field_expr(receiver, name)?;
                match field.constant? {
                    ConstValue::String(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
                ..
            } if is_string(&self.expr_type(expr)) => {
                let mut left = self.eval_const_string(lhs)?;
                let right = self.eval_const_string(rhs)?;
                left.push_str(&right);
                Some(left)
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.eval_const_int(cond)? != 0 {
                    self.eval_const_string(then_expr)
                } else {
                    self.eval_const_string(else_expr)
                }
            }
            _ => None,
        }
    }

    fn const_eval(&self, expr: &Expr) -> Option<ConstValue> {
        let ty = self.expr_type(expr);
        match ty {
            JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => self
                .eval_const_int(expr)
                .map(|value| ConstValue::Integer(value as i32)),
            JType::Long => self.eval_const_int(expr).map(ConstValue::Long),
            JType::Float => self
                .eval_const_float(expr)
                .map(|value| ConstValue::Float((value as f32).to_bits())),
            JType::Double => self
                .eval_const_float(expr)
                .map(|value| ConstValue::Double(value.to_bits())),
            JType::Object(name) if name == "java/lang/String" => {
                self.eval_const_string(expr).map(ConstValue::String)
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

    fn emit_expr(&mut self, expr: &Expr) -> JType {
        if let Some(value) = self.const_eval(expr) {
            let ty = self.expr_type(expr);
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
                    if field.flags & ACC_STATIC != 0 {
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        self.emit_u2(0xb2, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    } else {
                        if chain.is_empty() {
                            self.emit_op(0x2a);
                            self.push_stack(VType::Object(self.class.internal_name.clone()));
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
                    field.ty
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
                self.push_stack(VType::Object(self.class.internal_name.clone()));
                JType::Object(self.class.internal_name.clone())
            }
            Expr::Super(_) => {
                self.emit_op(0x2a);
                self.push_stack(VType::Object(self.class.internal_name.clone()));
                JType::Object(self.class.super_name.clone())
            }
            Expr::QualifiedThis(name, _) => {
                let target = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone());
                if target == self.class.internal_name || !self.emit_enclosing_instance(&target) {
                    self.emit_op(0x2a);
                    self.push_stack(VType::Object(self.class.internal_name.clone()));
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
                    self.push_stack(VType::Object(self.class.internal_name.clone()));
                }
                JType::Object(target)
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    self.emit_expr(receiver);
                    self.pop_stack();
                    self.emit_op(0xbe);
                    self.push_stack(VType::Int);
                    return JType::Int;
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let descriptor = field.ty.descriptor();
                    let owner = self.field_site_owner(receiver, &field);
                    if field.flags & ACC_STATIC != 0 {
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.emit_u2(0xb2, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    } else {
                        self.emit_expr(receiver);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.pop_stack();
                        self.emit_u2(0xb4, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    }
                    field.ty
                } else {
                    // Unsupported/unknown field access.
                    self.emit_expr(receiver);
                    JType::Object("java/lang/Object".into())
                }
            }
            Expr::Call { callee, args, .. } => self.emit_call(callee, args),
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
                let target_outer = self
                    .program
                    .class_by_internal(type_name)
                    .and_then(|class| class.outer_field.as_ref().map(|_| class.outer.clone()))
                    .flatten();
                let mut arg_types: Vec<JType> =
                    args.iter().map(|arg| self.expr_type(arg)).collect();
                if let Some(outer) = &target_outer {
                    arg_types.insert(0, JType::Object(outer.clone()));
                }
                let class_index = self.pool.class(type_name);
                self.emit_u2(0xbb, class_index);
                self.push_stack(VType::Object(type_name.clone()));
                self.emit_op(0x59);
                self.push_stack(VType::Object(type_name.clone()));
                if let Some(outer) = &target_outer {
                    if let Some(receiver) = receiver {
                        self.emit_expr_as(receiver, &JType::Object(outer.clone()));
                    } else if !self.emit_enclosing_instance(outer) {
                        self.emit_int(0);
                        self.pop_stack();
                        self.emit_op(0x01);
                        self.push_stack(VType::Null);
                    }
                }
                let ctor = self
                    .program
                    .resolve_constructor(type_name, &arg_types)
                    .or_else(|| external_method_info(type_name, "<init>", &arg_types, false));
                let descriptor = ctor.as_ref().map_or_else(
                    || make_ctor_descriptor(&arg_types),
                    |info| info.descriptor.clone(),
                );
                let user_params = ctor.as_ref().map(|m| {
                    if target_outer.is_some() && !m.params.is_empty() {
                        &m.params[1..]
                    } else {
                        &m.params[..]
                    }
                });
                self.emit_arguments(args, user_params);
                let methodref = self.pool.methodref(type_name, "<init>", &descriptor);
                for _ in 0..=arg_types.len() {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Object(type_name.clone());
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
                self.emit_expr(array);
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
                let else_label = self.new_label();
                let end_label = self.new_label();
                self.emit_cond_false(cond, else_label);
                self.emit_expr_as(then_expr, &result_ty);
                self.emit_goto(end_label);
                self.place_label(else_label);
                self.emit_expr_as(else_expr, &result_ty);
                self.place_label(end_label);
                result_ty
            }
            Expr::Cast { ty, expr, .. } => {
                let source_ty = self.expr_type(expr);
                self.emit_expr(expr);
                self.emit_cast_conversion(&source_ty, ty);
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
        let source = self.expr_type(expr);
        self.emit_expr(expr);
        self.convert_stack(&source, target);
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
        self.pop_stack();
    }

    fn convert_stack(&mut self, from: &JType, to: &JType) {
        if from == to || from == &JType::Void || to == &JType::Void {
            if from != to && !from.is_int_like() && !to.is_int_like() {
                // Reference widening/narrowing needs no bytecode.
            }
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
        if let (Some(wrapper), JType::Object(_)) = (wrapper, to) {
            let descriptor = format!("({})L{wrapper};", from.descriptor());
            let value_of = self.pool.methodref(wrapper, "valueOf", &descriptor);
            self.pop_stack();
            self.emit_u2(0xb8, value_of);
            self.push_stack(VType::Object(wrapper.to_string()));
            return;
        }
        if let JType::Object(name) = from {
            let unbox = match name.as_str() {
                "java/lang/Boolean" => Some((JType::Boolean, "booleanValue", "()Z")),
                "java/lang/Byte" => Some((JType::Byte, "byteValue", "()B")),
                "java/lang/Short" => Some((JType::Short, "shortValue", "()S")),
                "java/lang/Character" => Some((JType::Char, "charValue", "()C")),
                "java/lang/Integer" => Some((JType::Int, "intValue", "()I")),
                "java/lang/Long" => Some((JType::Long, "longValue", "()J")),
                "java/lang/Float" => Some((JType::Float, "floatValue", "()F")),
                "java/lang/Double" => Some((JType::Double, "doubleValue", "()D")),
                _ => None,
            };
            if let Some((primitive, method, descriptor)) = unbox
                && !to.is_reference()
            {
                let methodref = self.pool.methodref(name, method, descriptor);
                self.pop_stack();
                self.emit_u2(0xb6, methodref);
                self.push_stack(VType::from_jtype(&primitive));
                if &primitive != to {
                    self.convert_stack(&primitive, to);
                }
                return;
            }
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
                let result_ty = if lhs_ty == JType::Long {
                    JType::Long
                } else {
                    JType::Int
                };
                self.emit_expr_as(lhs, &result_ty);
                let rhs_ty = self.expr_type(rhs);
                self.emit_expr(rhs);
                if rhs_ty == JType::Long {
                    self.convert_stack(&rhs_ty, &JType::Int);
                }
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
        let all_const = parts.iter().all(|part| matches!(part, Expr::StringLit(..)));
        if all_const {
            let mut combined = String::new();
            for part in parts {
                if let Expr::StringLit(value, _) = part {
                    combined.push_str(value);
                }
            }
            let index = self.pool.string(&combined);
            self.emit_ldc(index);
            self.push_stack(VType::Object("java/lang/String".into()));
            return JType::Object("java/lang/String".into());
        }
        let mut recipe = String::new();
        let mut arg_exprs: Vec<&Expr> = Vec::new();
        let mut arg_types: Vec<JType> = Vec::new();
        for part in parts {
            match part {
                Expr::StringLit(value, _) => recipe.push_str(value),
                other => {
                    recipe.push('\u{0001}');
                    arg_exprs.push(other);
                    let ty = self.expr_type(other);
                    if ty.is_reference() && !is_string_concat_reference(&ty) {
                        arg_types.push(JType::Object("java/lang/String".into()));
                    } else {
                        arg_types.push(ty);
                    }
                }
            }
        }
        for (arg, ty) in arg_exprs.iter().zip(&arg_types) {
            self.emit_expr(arg);
            let actual = self.expr_type(arg);
            if actual != *ty {
                if actual.is_reference() && !is_string_concat_reference(&actual) && is_string(ty) {
                    let value_of = self.pool.methodref(
                        "java/lang/String",
                        "valueOf",
                        "(Ljava/lang/Object;)Ljava/lang/String;",
                    );
                    self.pop_stack();
                    self.emit_u2(0xb8, value_of);
                    self.push_stack(VType::Object("java/lang/String".into()));
                } else {
                    self.convert_stack(&actual, ty);
                }
            }
        }
        let mut descriptor = String::from("(");
        for ty in &arg_types {
            descriptor.push_str(&ty.descriptor());
        }
        descriptor.push_str(")Ljava/lang/String;");
        let bootstrap_index = if let Some(index) = self
            .bootstraps
            .iter()
            .position(|bootstrap| bootstrap.recipe == recipe)
        {
            index as u16
        } else {
            let index = self.bootstraps.len() as u16;
            self.bootstraps.push(BootstrapMethod { recipe });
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
        self.push_stack(VType::Object("java/lang/String".into()));
        JType::Object("java/lang/String".into())
    }

    fn flatten_concat<'b>(&self, expr: &'b Expr, parts: &mut Vec<&'b Expr>) {
        if let Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        } = expr
        {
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
                if ty.is_int_like() { JType::Int } else { ty }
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
                let ty = self.expr_type(expr);
                let promoted = if ty.is_int_like() { JType::Int } else { ty };
                self.emit_expr(expr);
                if promoted == JType::Int && self.expr_type(expr) != JType::Int {
                    self.convert_stack(&self.expr_type(expr), &JType::Int);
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
                let ty = self.expr_type(expr);
                let promoted = if ty.is_int_like() {
                    JType::Int
                } else {
                    ty.clone()
                };
                self.emit_expr(expr);
                if promoted == JType::Int && ty != JType::Int {
                    self.convert_stack(&ty, &JType::Int);
                }
                self.emit_int(-1);
                if promoted == JType::Long {
                    self.pop_stack();
                    self.emit_op(0x83); // lxor
                    self.pop_stack();
                    self.push_stack(VType::Long);
                } else {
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
                    if void_context {
                        // read, add, store for non-int locals
                        self.emit_load(&ty, slot);
                        self.emit_int(delta);
                        self.emit_binary_opcode_for_type(
                            if delta < 0 { BinOp::Sub } else { BinOp::Add },
                            &ty,
                        );
                        self.emit_store(&ty, slot);
                        return ty;
                    }
                    self.emit_load(&ty, slot);
                    if is_post {
                        // duplicate old value while computing new
                        // only handle 1-slot types
                        self.emit_op(0x59);
                        self.push_stack(VType::from_jtype(&ty));
                        self.emit_int(delta);
                        self.emit_binary_opcode_for_type(
                            if delta < 0 { BinOp::Sub } else { BinOp::Add },
                            &ty,
                        );
                        self.emit_store(&ty, slot);
                        return ty;
                    }
                    self.emit_int(delta);
                    self.emit_binary_opcode_for_type(
                        if delta < 0 { BinOp::Sub } else { BinOp::Add },
                        &ty,
                    );
                    self.emit_store(&ty, slot);
                    self.emit_load(&ty, slot);
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return self.emit_field_inc_dec(&field, None, delta, is_post, void_context);
                }
                JType::Int
            }
            Expr::Field { receiver, name, .. } => {
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return self.emit_field_inc_dec(
                        &field,
                        Some(receiver.as_ref()),
                        delta,
                        is_post,
                        void_context,
                    );
                }
                JType::Int
            }
            _ => JType::Int,
        }
    }

    fn emit_field_inc_dec(
        &mut self,
        field: &FieldInfo,
        receiver: Option<&Expr>,
        delta: i32,
        is_post: bool,
        void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        let is_static = field.flags & ACC_STATIC != 0;
        let owner = receiver.map_or_else(
            || self.class.internal_name.clone(),
            |recv| self.field_site_owner(recv, field),
        );
        if is_static {
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            self.emit_u2(0xb2, index);
            self.push_stack(VType::from_jtype(&field.ty));
            if is_post && !void_context {
                self.emit_op(0x59);
                self.push_stack(VType::from_jtype(&field.ty));
            }
            self.emit_int(delta);
            self.emit_binary_opcode_for_type(
                if delta < 0 { BinOp::Sub } else { BinOp::Add },
                &field.ty,
            );
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            if !(is_post && !void_context) {
                self.pop_stack();
                self.emit_u2(0xb3, index);
            } else {
                // stack has old, new; putstatic consumes new leaving old
                // putstatic pops new (top)
                let new_ty = self.pop_stack();
                self.pop_stack();
                self.emit_u2(0xb3, index);
                self.push_stack(new_ty);
            }
            return field.ty.clone();
        }
        let recv = receiver;
        if let Some(recv_expr) = recv
            && !is_static
        {
            self.emit_expr(recv_expr);
        }
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if is_post && !void_context {
            // receiver -> dup -> getfield gives [receiver, old]
            self.emit_op(0x59);
            self.push_stack(VType::Object(field.owner.clone()));
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
            // copy old below receiver for return? simple fallback: use dup_x1
            let old_ty = VType::from_jtype(&field.ty);
            let _ = old_ty;
        } else {
            self.emit_op(0x59);
            self.push_stack(VType::Object(field.owner.clone()));
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
        }
        self.emit_int(delta);
        self.emit_binary_opcode_for_type(
            if delta < 0 { BinOp::Sub } else { BinOp::Add },
            &field.ty,
        );
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if void_context || !is_post {
            if !is_post && !void_context {
                // leave new value on stack; duplicate value for putfield: stack
                // layout [old?] not implemented precisely
            }
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        } else {
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        }
        field.ty.clone()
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
                            if ty.is_wide() {
                                self.emit_op(0x5a); // dup2
                                self.push_stack(VType::from_jtype(&ty));
                            } else {
                                self.emit_op(0x59); // dup
                                self.push_stack(VType::from_jtype(&ty));
                            }
                            self.emit_store(&ty, slot);
                        }
                        return ty;
                    }
                    if let Expr::IntLit(value, _) = rhs
                        && (ty.is_int_like() || ty == JType::Boolean)
                        && op != AssignOp::Assign
                    {
                        // javac uses iinc for int +=/-= constant.
                        if matches!(op, AssignOp::AddAssign | AssignOp::SubAssign) {
                            let delta = if op == AssignOp::AddAssign {
                                *value
                            } else {
                                value.wrapping_neg()
                            };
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
                    self.emit_expr(rhs);
                    let op_bin = assign_to_binop(op);
                    let promoted = if ty.is_int_like() {
                        JType::Int
                    } else {
                        ty.clone()
                    };
                    self.emit_binary_opcode_for_type(op_bin, &promoted);
                    self.convert_stack(&promoted, &ty);
                    if void_context {
                        self.emit_store(&ty, slot);
                    } else {
                        if ty.is_wide() {
                            self.emit_op(0x5a);
                            self.push_stack(VType::from_jtype(&ty));
                        } else {
                            self.emit_op(0x59);
                            self.push_stack(VType::from_jtype(&ty));
                        }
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
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_store_opcode(&element));
                    return element;
                }
                element
            }
            Expr::Field { receiver, name, .. } => {
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let owner = self.field_site_owner(receiver, &field);
                    if field.flags & ACC_STATIC != 0 {
                        return self.emit_field_assignment(field, owner, op, rhs, void_context);
                    }
                    if op == AssignOp::Assign {
                        let descriptor = field.ty.descriptor();
                        self.emit_expr(receiver);
                        self.emit_expr_as(rhs, &field.ty);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, index);
                        return field.ty;
                    }
                    // Compound field assignment: receiver.field op= rhs
                    let descriptor = field.ty.descriptor();
                    let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                    let receiver_ty = self.expr_type(receiver);
                    self.emit_expr_as(receiver, &receiver_ty);
                    self.emit_op(0x59);
                    if let Some(top) = self.stack.last() {
                        self.push_stack(top.clone());
                    }
                    self.pop_stack();
                    self.emit_u2(0xb4, index);
                    self.push_stack(VType::from_jtype(&field.ty));
                    self.emit_expr(rhs);
                    let bin = assign_to_binop(op);
                    let promoted = if field.ty.is_int_like() {
                        JType::Int
                    } else {
                        field.ty.clone()
                    };
                    self.emit_binary_opcode_for_type(bin, &promoted);
                    self.convert_stack(&promoted, &field.ty);
                    if !void_context {
                        if field.ty.is_wide() {
                            self.emit_op(0x5c);
                        } else {
                            self.emit_op(0x5b);
                        }
                    }
                    let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_u2(0xb5, index);
                    return field.ty;
                }
                JType::Int
            }
            _ => JType::Int,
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
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if field.flags & ACC_STATIC != 0 {
            return self.emit_field_assignment(field, owner, op, rhs, void_context);
        }
        if op == AssignOp::Assign {
            let _ = self.emit_load_this_at_chain(chain);
            self.emit_expr_as(rhs, &field.ty);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        } else {
            let _ = self.emit_load_this_at_chain(chain);
            self.emit_op(0x59);
            self.push_stack(VType::Object(owner.clone()));
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
            self.emit_expr(rhs);
            let bin = assign_to_binop(op);
            let promoted = if field.ty.is_int_like() {
                JType::Int
            } else {
                field.ty.clone()
            };
            self.emit_binary_opcode_for_type(bin, &promoted);
            self.convert_stack(&promoted, &field.ty);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        }
        field.ty
    }

    fn emit_field_assignment(
        &mut self,
        field: FieldInfo,
        owner: String,
        op: AssignOp,
        rhs: &Expr,
        _void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        if field.flags & ACC_STATIC != 0 {
            if op == AssignOp::Assign {
                self.emit_expr_as(rhs, &field.ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.pop_stack();
                self.emit_u2(0xb3, index);
            } else {
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.emit_u2(0xb2, index);
                self.push_stack(VType::from_jtype(&field.ty));
                self.emit_expr(rhs);
                let bin = assign_to_binop(op);
                let promoted = if field.ty.is_int_like() {
                    JType::Int
                } else {
                    field.ty.clone()
                };
                self.emit_binary_opcode_for_type(bin, &promoted);
                self.convert_stack(&promoted, &field.ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.pop_stack();
                self.emit_u2(0xb3, index);
            }
            return field.ty;
        }
        // Instance field via implicit this (Name expression).
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if op == AssignOp::Assign {
            self.emit_op(0x2a);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.emit_expr_as(rhs, &field.ty);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        } else {
            self.emit_op(0x2a);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.emit_op(0x59);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
            self.emit_expr(rhs);
            let bin = assign_to_binop(op);
            let promoted = if field.ty.is_int_like() {
                JType::Int
            } else {
                field.ty.clone()
            };
            self.emit_binary_opcode_for_type(bin, &promoted);
            self.convert_stack(&promoted, &field.ty);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        }
        field.ty
    }

    fn emit_call(&mut self, callee: &Expr, args: &[Expr]) -> JType {
        // Constructor chaining super(...)/this(...) is handled in constructors;
        // if encountered elsewhere, compile as a no-op void call.
        if let Expr::Super(_) | Expr::This(_) = callee {
            return JType::Void;
        }
        if let Some((info, kind)) = self.resolve_call(callee, args) {
            let pack_varargs = info.flags & crate::model::ACC_VARARGS != 0
                && !info.params.is_empty()
                && (args.len() != info.params.len()
                    || !args.last().is_some_and(|last| {
                        simple_assignable(&self.expr_type(last), info.params.last().unwrap())
                    }));
            match callee {
                Expr::Name(..) => {
                    if kind != CallKind::Static {
                        self.emit_op(0x2a);
                        self.push_stack(VType::Object(self.class.internal_name.clone()));
                    }
                }
                Expr::Field { receiver, .. } if kind != CallKind::Static => {
                    self.emit_expr(receiver);
                }
                _ => {}
            }
            if pack_varargs {
                let fixed = info.params.len() - 1;
                let fixed_count = fixed.min(args.len());
                let fixed_params: Vec<JType> = info.params[..fixed].to_vec();
                self.emit_arguments(&args[..fixed_count], Some(&fixed_params[..fixed_count]));
                let element = match info.params.last() {
                    Some(JType::Array(element)) => (**element).clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                let extra = &args[fixed_count..];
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
            } else {
                self.emit_arguments(args, Some(&info.params));
            }
            let owner = self.call_site_owner(callee, &info);
            let interface_owner = info.flags & crate::model::ACC_INTERFACE != 0
                || self
                    .program
                    .class_by_internal(&owner)
                    .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0);
            let pop_count = if pack_varargs {
                info.params.len().max(1) + usize::from(kind != CallKind::Static)
            } else {
                args.len() + usize::from(kind != CallKind::Static)
            };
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
            if info.return_ty != JType::Void {
                self.push_stack(VType::from_jtype(&info.return_ty));
            }
            info.return_ty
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
        if to.is_reference() && from.is_reference() && from != to {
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
        match expr {
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    self.emit_cond_false(lhs, target);
                    self.emit_cond_false(rhs, target);
                }
                BinOp::OrOr => {
                    let skip_rhs = self.new_label();
                    self.emit_cond_true(lhs, skip_rhs);
                    self.emit_cond_false(rhs, target);
                    self.place_label(skip_rhs);
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, false, target);
                }
                _ => {
                    self.emit_expr(expr);
                    self.pop_stack();
                    self.emit_branch(0x99, target); // ifeq
                }
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => self.emit_cond_true(inner, target),
            _ => {
                self.emit_expr(expr);
                self.pop_stack();
                self.emit_branch(0x99, target); // ifeq
            }
        }
    }

    fn emit_cond_true(&mut self, expr: &Expr, target: usize) {
        match expr {
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    let skip = self.new_label();
                    self.emit_cond_false(lhs, skip);
                    self.emit_cond_true(rhs, target);
                    self.place_label(skip);
                }
                BinOp::OrOr => {
                    self.emit_cond_true(lhs, target);
                    self.emit_cond_true(rhs, target);
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, true, target);
                }
                _ => {
                    self.emit_expr(expr);
                    self.pop_stack();
                    self.emit_branch(0x9a, target); // ifne
                }
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => self.emit_cond_false(inner, target),
            _ => {
                self.emit_expr(expr);
                self.pop_stack();
                self.emit_branch(0x9a, target); // ifne
            }
        }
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
        if matches!(op, BinOp::Eq | BinOp::Ne) && (lhs_ty.is_reference() || rhs_ty.is_reference()) {
            if matches!(rhs, Expr::NullLit(_)) || matches!(lhs, Expr::NullLit(_)) {
                let (value, is_lhs_null) = if matches!(rhs, Expr::NullLit(_)) {
                    (lhs, false)
                } else {
                    (rhs, true)
                };
                let _ = is_lhs_null;
                self.emit_expr(value);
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
            self.emit_expr(lhs);
            self.emit_expr(rhs);
            self.pop_stack();
            self.pop_stack();
            let opcode = match (op, jump_on_true) {
                (BinOp::Eq, true) | (BinOp::Ne, false) => 0xa5, // if_acmpeq
                _ => 0xa6,                                      // if_acmpne
            };
            self.emit_branch(opcode, target);
            return;
        }
        let operand_ty = numeric_promote(&lhs_ty, &rhs_ty);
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
            self.emit_expr(rhs);
            self.pop_stack();
            let swapped = swap_comparison(op);
            let branch = single_branch_opcode(swapped, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        if rhs_zero && !lhs_zero {
            self.emit_expr(lhs);
            self.pop_stack();
            let branch = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        self.emit_expr(lhs);
        self.emit_expr(rhs);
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
        self.emit_block_contents(block);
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
        match statement {
            Stmt::Block(block) => self.emit_block(block),
            Stmt::LocalVar {
                ty,
                declarations,
                line,
            } => {
                for declaration in declarations {
                    self.set_line(declaration.line.max(*line));
                    let mut declaration_ty = ty.clone();
                    for _ in 0..declaration.dims {
                        declaration_ty = JType::Array(Box::new(declaration_ty));
                    }
                    if let Some(init) = &declaration.init {
                        let init_ty = self.expr_type(init);
                        let declared_ty = if is_var_type(ty) {
                            init_ty.clone()
                        } else {
                            declaration_ty.clone()
                        };
                        if is_var_type(ty) {
                            self.emit_expr(init);
                        } else {
                            self.emit_expr_as(init, &declared_ty);
                        }
                        let slot = self.allocate_slot(declared_ty.slots());
                        self.emit_store(&declared_ty, slot);
                        let start = self.code.len() as u32;
                        self.declare_local(&declaration.name, declared_ty, slot, start);
                    } else {
                        let slot = self.allocate_slot(declaration_ty.slots());
                        let start = self.code.len() as u32;
                        self.declare_local(&declaration.name, declaration_ty, slot, start);
                    }
                }
            }
            Stmt::Expr { expr, line } => {
                self.set_line(*line);
                self.emit_expr_void(expr);
            }
            Stmt::Return { value, line } => {
                self.set_line(*line);
                if let Some(value) = value {
                    let return_ty = self.method.return_ty.clone();
                    self.emit_expr_as(value, &return_ty);
                    self.pop_stack();
                    let opcode = return_opcode(&return_ty);
                    self.emit_op(opcode);
                } else {
                    self.emit_op(0xb1);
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
                }
            }
            Stmt::While { cond, body, line } => {
                let head = self.new_label();
                let end = self.new_label();
                self.place_label(head);
                self.set_line(cond.line().max(*line));
                self.emit_cond_false(cond, end);
                self.loops.push(LoopContext {
                    break_label: end,
                    continue_label: Some(head),
                });
                self.emit_stmt(body);
                self.loops.pop();
                if self.reachable {
                    self.emit_goto(head);
                }
                self.place_label(end);
            }
            Stmt::DoWhile { body, cond, line } => {
                let body_label = self.new_label();
                let end_label = self.new_label();
                self.place_label(body_label);
                self.loops.push(LoopContext {
                    break_label: end_label,
                    continue_label: Some(body_label),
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
                if let Some(cond) = cond {
                    self.set_line(cond.line().max(*line));
                    self.emit_cond_false(cond, end);
                }
                self.loops.push(LoopContext {
                    break_label: end,
                    continue_label: Some(update_label),
                });
                self.emit_stmt(body);
                self.loops.pop();
                if self.reachable {
                    self.place_label(update_label);
                    for expr in update {
                        self.set_line(expr.line());
                        self.emit_expr_void(expr);
                    }
                    self.emit_goto(head);
                }
                self.place_label(end);
                self.pop_scope();
            }
            Stmt::EnhancedFor {
                var_name,
                var_ty,
                iterable,
                body,
                line,
            } => {
                let iter_ty = self.expr_type(iterable);
                self.push_scope();
                if let JType::Array(element) = iter_ty.clone() {
                    let element_ty = if is_var_type(var_ty) {
                        element.as_ref().clone()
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
                    self.emit_op(array_load_opcode(&element_ty));
                    self.push_stack(VType::from_jtype(&element_ty));
                    self.emit_store(&element_ty, var_slot);
                    let start = self.code.len() as u32;
                    self.declare_local(var_name, element_ty.clone(), var_slot, start);
                    self.loops.push(LoopContext {
                        break_label: end,
                        continue_label: Some(cont),
                    });
                    self.emit_stmt(body);
                    self.loops.pop();
                    if self.reachable {
                        self.place_label(cont);
                        self.set_line(*line);
                        self.emit_u1(0x84, index_slot as u8);
                        self.code.push(1);
                        self.emit_goto(head);
                    }
                    self.pop_scope();
                    self.place_label(end);
                } else {
                    let element_ty = if is_var_type(var_ty) {
                        JType::Object("java/lang/Object".into())
                    } else {
                        var_ty.clone()
                    };
                    let owner = match &iter_ty {
                        JType::Object(name) => name.clone(),
                        _ => "java/lang/Iterable".into(),
                    };
                    self.set_line(*line);
                    self.emit_expr(iterable);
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
                    if element_ty != JType::Object("java/lang/Object".into()) {
                        let target = match &element_ty {
                            JType::Object(name) => name.clone(),
                            other => other.descriptor(),
                        };
                        let class_index = self.pool.class(&target);
                        self.emit_u2(0xc0, class_index);
                    }
                    self.push_stack(VType::from_jtype(&element_ty));
                    self.emit_store(&element_ty, var_slot);
                    let start = self.code.len() as u32;
                    self.declare_local(var_name, element_ty.clone(), var_slot, start);
                    self.loops.push(LoopContext {
                        break_label: end,
                        continue_label: Some(head),
                    });
                    self.emit_stmt(body);
                    self.loops.pop();
                    if self.reachable {
                        if let Stmt::Block(block) = body.as_ref() {
                            self.set_line(block.closing_line);
                        }
                        self.emit_goto(head);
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
                self.set_line(*line);
                let end = self.new_label();
                let field =
                    self.pool
                        .fieldref(&self.class.internal_name, "$assertionsDisabled", "Z");
                self.emit_u2(0xb2, field);
                self.push_stack(VType::Int);
                self.pop_stack();
                self.emit_branch(0x9a, end);
                self.set_line(*line);
                self.emit_cond_true(cond, end);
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
                let case_labels: Vec<usize> = (0..cases.len()).map(|_| self.new_label()).collect();
                let end = self.new_label();
                let default_case = cases
                    .iter()
                    .position(|case| case.labels.iter().any(Option::is_none));
                let default_label = default_case.map_or(end, |index| case_labels[index]);
                let mut keyed: Vec<(i64, usize)> = Vec::new();
                for (index, case) in cases.iter().enumerate() {
                    for label in case.labels.iter().flatten() {
                        if let Some(value) = self.eval_const_int(label) {
                            keyed.push((value, index));
                        }
                    }
                }
                self.set_line(*line);
                let selector_ty = self.expr_type(selector);
                self.emit_expr_as(selector, &JType::Int);
                self.pop_stack();
                if !keyed.is_empty() {
                    for &label in &case_labels {
                        self.reference_label(label, Vec::new());
                    }
                    if default_case.is_none() {
                        self.reference_label(end, Vec::new());
                    }
                    keyed.sort_by_key(|(value, _)| *value);
                    keyed.dedup_by_key(|(value, _)| *value);
                    let min_key = keyed.first().map_or(0, |(value, _)| *value);
                    let max_key = keyed.last().map_or(0, |(value, _)| *value);
                    let span = max_key - min_key + 1;
                    let use_table = keyed.len() > 2
                        && span <= 2 * keyed.len() as i64
                        && span <= i64::from(i32::MAX);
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
                let _ = selector_ty;
                self.loops.push(LoopContext {
                    break_label: end,
                    continue_label: None,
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
                            self.reachable = false;
                            break;
                        }
                        self.emit_stmt(statement);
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
                line: _,
            } => {
                if !resources.is_empty() && catches.is_empty() && finally.is_none() {
                    self.emit_twr(resources, body);
                    return;
                }
                let start_label = self.new_label();
                let end_try_label = self.new_label();
                let end_label = self.new_label();
                self.place_label(start_label);
                self.emit_block(body);
                self.place_label(end_try_label);
                let throwable_ty = JType::Object("java/lang/Throwable".into());
                if catches.is_empty() {
                    if let Some(finally) = finally {
                        if self.reachable {
                            self.emit_block(finally);
                            if self.reachable {
                                self.set_line(finally.closing_line);
                                self.emit_goto(end_label);
                            }
                        }
                        let handler_label = self.new_label();
                        self.place_handler_label(
                            handler_label,
                            alloc::vec![VType::Object("java/lang/Throwable".into())],
                        );
                        self.set_line(block_first_line(finally));
                        self.push_scope();
                        let slot = self.allocate_slot(1);
                        self.emit_store(&throwable_ty, slot);
                        let start_pc = self.code.len() as u32;
                        self.declare_local("", throwable_ty.clone(), slot, start_pc);
                        self.emit_block(finally);
                        if self.reachable {
                            self.set_line(finally.closing_line);
                            self.emit_load(&throwable_ty, slot);
                            self.pop_stack();
                            self.emit_op(0xbf);
                            self.reachable = false;
                        }
                        self.pop_scope();
                        self.pending_handlers.push(PendingHandler {
                            start: start_label,
                            end: end_try_label,
                            handler: handler_label,
                            catch_index: 0,
                        });
                        self.place_label(end_label);
                    } else {
                        self.place_label(end_label);
                    }
                } else if finally.is_none() {
                    let mut catch_labels = Vec::new();
                    for _ in catches {
                        catch_labels.push(self.new_label());
                    }
                    if self.reachable {
                        self.set_line(*end_line);
                        self.emit_goto(end_label);
                    }
                    for (index, clause) in catches.iter().enumerate() {
                        let handler_label = catch_labels[index];
                        let handler_ty = match &clause.ty {
                            JType::Object(name) => name.clone(),
                            _ => "java/lang/Throwable".into(),
                        };
                        let catch_index = self.pool.class(&handler_ty);
                        self.place_handler_label(
                            handler_label,
                            alloc::vec![VType::Object(handler_ty.clone())],
                        );
                        self.set_line(clause.line);
                        self.push_scope();
                        let slot = self.allocate_slot(clause.ty.slots());
                        self.emit_store(&clause.ty, slot);
                        let start_pc = self.code.len() as u32;
                        self.declare_local(&clause.name, clause.ty.clone(), slot, start_pc);
                        self.emit_block(&clause.body);
                        self.pop_scope();
                        self.pending_handlers.push(PendingHandler {
                            start: start_label,
                            end: end_try_label,
                            handler: handler_label,
                            catch_index,
                        });
                        if self.reachable && index + 1 < catches.len() {
                            self.set_line(clause.body.closing_line);
                            self.emit_goto(end_label);
                        }
                    }
                    self.place_label(end_label);
                } else {
                    let finally = finally.as_ref().expect("checked above");
                    let finally_handler = self.new_label();
                    if self.reachable {
                        self.emit_block(finally);
                        if self.reachable {
                            self.set_line(finally.closing_line);
                            self.emit_goto(end_label);
                        }
                    }
                    let mut catch_labels = Vec::new();
                    for _ in catches {
                        catch_labels.push(self.new_label());
                    }
                    let mut catch_ranges = Vec::new();
                    for (index, clause) in catches.iter().enumerate() {
                        let handler_label = catch_labels[index];
                        let handler_ty = match &clause.ty {
                            JType::Object(name) => name.clone(),
                            _ => "java/lang/Throwable".into(),
                        };
                        let catch_index = self.pool.class(&handler_ty);
                        self.place_handler_label(
                            handler_label,
                            alloc::vec![VType::Object(handler_ty.clone())],
                        );
                        self.set_line(clause.line);
                        self.push_scope();
                        let slot = self.allocate_slot(clause.ty.slots());
                        self.emit_store(&clause.ty, slot);
                        let start_pc = self.code.len() as u32;
                        self.declare_local(&clause.name, clause.ty.clone(), slot, start_pc);
                        self.emit_block(&clause.body);
                        let catch_end = self.new_label();
                        self.place_label(catch_end);
                        catch_ranges.push((handler_label, catch_end));
                        self.pending_handlers.push(PendingHandler {
                            start: start_label,
                            end: end_try_label,
                            handler: handler_label,
                            catch_index,
                        });
                        if self.reachable {
                            self.emit_block(finally);
                            if self.reachable {
                                self.set_line(finally.closing_line);
                                self.emit_goto(end_label);
                            }
                        }
                        self.pop_scope();
                    }
                    self.place_handler_label(
                        finally_handler,
                        alloc::vec![VType::Object("java/lang/Throwable".into())],
                    );
                    self.set_line(block_first_line(finally));
                    self.push_scope();
                    let slot = self.allocate_fresh_slot(1);
                    self.emit_store(&throwable_ty, slot);
                    let start_pc = self.code.len() as u32;
                    self.declare_local("", throwable_ty.clone(), slot, start_pc);
                    self.emit_block(finally);
                    if self.reachable {
                        self.set_line(finally.closing_line);
                        self.emit_load(&throwable_ty, slot);
                        self.pop_stack();
                        self.emit_op(0xbf);
                        self.reachable = false;
                    }
                    self.pop_scope();
                    self.pending_handlers.push(PendingHandler {
                        start: start_label,
                        end: end_try_label,
                        handler: finally_handler,
                        catch_index: 0,
                    });
                    for (start, end) in catch_ranges {
                        self.pending_handlers.push(PendingHandler {
                            start,
                            end,
                            handler: finally_handler,
                            catch_index: 0,
                        });
                    }
                    self.place_label(end_label);
                }
            }
            Stmt::Break { line } => {
                self.set_line(*line);
                if let Some(loops) = self.loops.last() {
                    let target = loops.break_label;
                    self.emit_goto(target);
                    self.reachable = false;
                }
            }
            Stmt::Continue { line } => {
                self.set_line(*line);
                if let Some(target) = self
                    .loops
                    .iter()
                    .rev()
                    .find_map(|loops| loops.continue_label)
                {
                    self.emit_goto(target);
                    self.reachable = false;
                }
            }
            Stmt::Throw { value, line } => {
                self.set_line(*line);
                self.emit_expr(value);
                self.pop_stack();
                self.emit_op(0xbf);
                self.reachable = false;
            }
            Stmt::Empty => {}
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

fn constructor_call(statement: &Stmt) -> Option<(bool, &[Expr])> {
    let Stmt::Expr {
        expr: Expr::Call { callee, args, .. },
        ..
    } = statement
    else {
        return None;
    };
    match callee.as_ref() {
        Expr::Super(_) => Some((false, args)),
        Expr::This(_) => Some((true, args)),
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
        Stmt::Empty => 0,
    }
}

fn block_first_line(block: &Block) -> u32 {
    block
        .statements
        .first()
        .map_or(block.closing_line, statement_line)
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

fn is_var_type(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "var")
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
        is_constructor: false,
    })
}
