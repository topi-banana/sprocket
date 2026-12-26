use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::model::{
    ACC_BRIDGE, ACC_ENUM, ACC_FINAL, ACC_INTERFACE, ACC_PRIVATE, ACC_STATIC, ACC_SUPER,
    ACC_SYNTHETIC, AccessorInfo, AccessorKind, AnnotationDecl, AnnotationValue, AssignOp, Block,
    BridgeInfo, CaptureVar, ClassDecl, ConstValue, EnumSwitchMapInfo, Expr, FieldDecl, InitItem,
    JType, MethodDecl, Param, Stmt, UnaryOp, jtype_from_descriptor, jtypes_from_descriptor,
};

#[derive(Debug, Clone)]
pub(crate) struct FieldInfo {
    pub owner: String,
    pub name: String,
    pub ty: JType,
    pub flags: u16,
    pub constant: Option<ConstValue>,
}

#[derive(Debug, Clone)]
pub(crate) struct QualifiedSuperAccessor {
    pub acc_owner: String,
    pub name: String,
    pub descriptor: String,
    pub params: Vec<JType>,
    pub return_ty: JType,
    pub has_receiver: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct MethodInfo {
    pub owner: String,
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub return_ty: JType,
    pub params: Vec<JType>,
    pub varargs_generic: bool,
    #[allow(dead_code)]
    pub is_constructor: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct EnumSwitchMapState {
    pub enum_name: String,
    pub field_name: String,
    pub constants: Vec<(String, i32)>,
    pub line: u32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct EnumSwitchHelperState {
    pub class_name: String,
    pub maps: Vec<EnumSwitchMapState>,
}

pub(crate) struct Program {
    pub classes: Vec<ClassDecl>,
    pub index: BTreeMap<String, usize>,
    pub roots: BTreeMap<String, String>,
    pub enum_switches: RefCell<BTreeMap<String, EnumSwitchHelperState>>,
    pub qualified_super_accessors: BTreeMap<u32, Vec<QualifiedSuperAccessor>>,
}

impl Program {
    pub(crate) fn is_assignable(&self, from: &JType, to: &JType) -> bool {
        if from == to {
            return true;
        }
        if matches!(from, JType::Null) && to.is_reference() {
            return true;
        }
        match (from, to) {
            (
                JType::Byte,
                JType::Short | JType::Int | JType::Long | JType::Float | JType::Double,
            )
            | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
            | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
            | (JType::Int, JType::Long | JType::Float | JType::Double)
            | (JType::Long, JType::Float | JType::Double)
            | (JType::Float, JType::Double) => true,
            (JType::Object(_), JType::Object(_)) => is_subtype(from, to, &self.classes),
            (JType::Array(_), JType::Object(name)) => {
                name == "java/lang/Object"
                    || name == "java/lang/Cloneable"
                    || name == "java/io/Serializable"
            }
            (JType::Array(a), JType::Array(b)) => self.is_assignable(a, b),
            _ => false,
        }
    }

    pub(crate) fn new(mut classes: Vec<ClassDecl>) -> Self {
        propagate_constants(&mut classes);
        resolve_annotation_constants(&mut classes);
        assign_captured_vars(&mut classes);
        assign_expr_site_ids(&mut classes);
        let needs = analyze_outer_field_needs(&classes);
        let needed_by_class: Vec<bool> = classes
            .iter()
            .zip(needs)
            .map(|(class, needed)| class.outer_field.is_some() && needed)
            .collect();
        for (class, needs_field) in classes.iter_mut().zip(needed_by_class) {
            class.needs_outer_field = needs_field;
            if !needs_field {
                if let Some(outer_field) = class.outer_field.clone() {
                    class
                        .fields
                        .retain(|field| !(field.name == outer_field && field.flags & 0x1000 != 0));
                }
            }
        }
        let bridges: Vec<Vec<MethodDecl>> = classes
            .iter()
            .map(|class| compute_bridges(class, &classes))
            .collect();
        for (class, bridge_methods) in classes.iter_mut().zip(bridges) {
            class.methods.extend(bridge_methods);
        }
        let mut index = BTreeMap::new();
        for (position, class) in classes.iter().enumerate() {
            index.insert(class.internal_name.clone(), position);
            index.entry(class.name.clone()).or_insert(position);
        }
        let mut parent_of: BTreeMap<String, Option<String>> = BTreeMap::new();
        for class in &classes {
            parent_of.insert(class.internal_name.clone(), class.outer.clone());
        }
        let mut roots = BTreeMap::new();
        for class in &classes {
            let mut current = class.internal_name.clone();
            let mut guard = 0;
            while guard < 64 {
                guard += 1;
                match parent_of.get(&current).cloned().flatten() {
                    Some(parent) => current = parent,
                    None => break,
                }
            }
            roots.insert(class.internal_name.clone(), current);
        }
        let mut program = Self {
            classes,
            index,
            roots,
            enum_switches: RefCell::new(BTreeMap::new()),
            qualified_super_accessors: BTreeMap::new(),
        };
        program.generate_qualified_super_accessors();
        program
    }

    fn class_name_for(&self, class: &ClassDecl, name: &str) -> Option<String> {
        if let Some(found) = self.class_by_name(name) {
            return Some(found.internal_name.clone());
        }
        crate::model::resolve_type_name(
            &class.imports,
            &class.wildcard_imports,
            &class.package,
            &class.declared,
            name,
        )
    }

    fn qualified_super_parts(&self, target_name: &str) -> Option<(String, String)> {
        let target = self.class_by_name(target_name)?;
        let target_internal = target.internal_name.clone();
        let lookup = if target.flags & ACC_INTERFACE != 0 {
            target_internal.clone()
        } else {
            target.super_name.clone()
        };
        Some((target_internal, lookup))
    }

    fn accessor_method_info(
        &self,
        lookup: &str,
        name: &str,
        arg_count: usize,
    ) -> Option<(String, String, Vec<JType>, JType, bool)> {
        let mut queue: Vec<String> = alloc::vec![lookup.to_string()];
        let mut visited: Vec<String> = Vec::new();
        while let Some(current) = queue.pop() {
            if visited.contains(&current) {
                continue;
            }
            visited.push(current.clone());
            if let Some(class) = self.class_by_internal(&current) {
                for method in &class.methods {
                    if !method.is_constructor
                        && method.name == name
                        && method.params.len() == arg_count
                    {
                        return Some((
                            current.clone(),
                            method.descriptor.clone(),
                            method.params.iter().map(|p| p.ty.clone()).collect(),
                            method.return_ty.clone(),
                            method.flags & ACC_STATIC != 0,
                        ));
                    }
                }
                for interface in class.interfaces.iter().rev() {
                    queue.push(interface.clone());
                }
                if class.super_name != "java/lang/Object" {
                    queue.push(class.super_name.clone());
                }
            } else if let Some(info) = crate::jdk_lookup::class_info(&current) {
                for sig in crate::jdk_lookup::methods_named(&current, name) {
                    let params = jtypes_from_descriptor(sig.params);
                    if params.len() == arg_count {
                        let descriptor = format!("({}){}", sig.params, sig.ret);
                        let return_ty = jtype_from_descriptor(sig.ret);
                        return Some((
                            current.clone(),
                            descriptor,
                            params,
                            return_ty,
                            sig.is_static,
                        ));
                    }
                }
                for interface in info.interfaces.iter().rev() {
                    queue.push((*interface).to_string());
                }
                if !info.super_name.is_empty() {
                    queue.push(info.super_name.to_string());
                }
            }
        }
        None
    }

    fn generate_qualified_super_accessors(&mut self) {
        let mut sites: Vec<SuperAccessSite> = Vec::new();
        for class in &self.classes {
            for method in &class.methods {
                if let Some(body) = &method.body {
                    collect_super_sites_block(body, &class.internal_name, &mut sites);
                }
            }
            for item in &class.instance_init {
                collect_super_sites_init(item, &class.internal_name, &mut sites);
            }
            for item in &class.static_init {
                collect_super_sites_init(item, &class.internal_name, &mut sites);
            }
            for constant in &class.enum_constants {
                for arg in &constant.args {
                    collect_super_sites_expr(arg, &class.internal_name, &mut sites);
                }
            }
        }
        let mut additions: Vec<(String, MethodDecl)> = Vec::new();
        let mut site_map: BTreeMap<u32, Vec<QualifiedSuperAccessor>> = BTreeMap::new();
        let mut next_anum = 0usize;
        let mut reused_nums: BTreeMap<(String, String, String, String, bool), usize> =
            BTreeMap::new();
        let mut generated_methods: BTreeMap<(String, String), bool> = BTreeMap::new();
        for site in sites {
            let Some(source_class) = self.class_by_internal(&site.class).cloned() else {
                continue;
            };
            let Some(target_name) = self.class_name_for(&source_class, &site.target) else {
                continue;
            };
            let Some((target_internal, lookup)) = self.qualified_super_parts(&target_name) else {
                continue;
            };
            let Some(target_class) = self.class_by_internal(&target_internal).cloned() else {
                continue;
            };
            if target_class.flags & ACC_INTERFACE != 0
                && source_class
                    .interfaces
                    .iter()
                    .any(|interface| interface == &target_internal)
            {
                continue;
            }
            let resolve_field = |this: &Self| -> Option<FieldInfo> {
                this.resolve_field(&lookup, &site.name).or_else(|| {
                    crate::jdk_lookup::find_field_in_hierarchy(&lookup, &site.name).map(|sig| {
                        let mut flags = 0u16;
                        if sig.is_static {
                            flags |= ACC_STATIC;
                        }
                        FieldInfo {
                            owner: sig.owner.to_string(),
                            name: sig.name.to_string(),
                            ty: jtype_from_descriptor(sig.desc),
                            flags,
                            constant: None,
                        }
                    })
                })
            };
            enum SiteResolved {
                One {
                    member_owner: String,
                    member_name: String,
                    member_desc: String,
                    member_ty: JType,
                    member_static: bool,
                    kind: AccessorKind,
                    acode: u8,
                    extra_params: Vec<JType>,
                },
                BoxedPostop {
                    member_owner: String,
                    member_name: String,
                    member_desc: String,
                    member_ty: JType,
                    member_static: bool,
                    op: UnaryOp,
                },
            }
            let resolved = match site.kind.clone() {
                SuperSiteKind::FieldGet => {
                    let Some(field) = resolve_field(self) else {
                        continue;
                    };
                    SiteResolved::One {
                        member_owner: field.owner,
                        member_name: field.name,
                        member_desc: field.ty.descriptor(),
                        member_ty: field.ty,
                        member_static: field.flags & ACC_STATIC != 0,
                        kind: AccessorKind::FieldGet,
                        acode: 1,
                        extra_params: Vec::new(),
                    }
                }
                SuperSiteKind::FieldSet => {
                    let Some(field) = resolve_field(self) else {
                        continue;
                    };
                    let ty = field.ty.clone();
                    SiteResolved::One {
                        member_owner: field.owner,
                        member_name: field.name,
                        member_desc: field.ty.descriptor(),
                        member_ty: field.ty,
                        member_static: field.flags & ACC_STATIC != 0,
                        kind: AccessorKind::FieldAssign,
                        acode: 3,
                        extra_params: alloc::vec![ty],
                    }
                }
                SuperSiteKind::FieldBinary(op) => {
                    let Some(field) = resolve_field(self) else {
                        continue;
                    };
                    let Some(acode) = access_assign_code(field.ty.clone(), op) else {
                        continue;
                    };
                    let rhs_ty = if matches!(
                        op,
                        AssignOp::ShlAssign | AssignOp::ShrAssign | AssignOp::UshrAssign
                    ) || field.ty.is_int_like()
                    {
                        JType::Int
                    } else {
                        field.ty.clone()
                    };
                    SiteResolved::One {
                        member_owner: field.owner,
                        member_name: field.name,
                        member_desc: field.ty.descriptor(),
                        member_ty: field.ty,
                        member_static: field.flags & ACC_STATIC != 0,
                        kind: AccessorKind::FieldBinary(op),
                        acode,
                        extra_params: alloc::vec![rhs_ty],
                    }
                }
                SuperSiteKind::FieldUnary { op } => {
                    let Some(field) = resolve_field(self) else {
                        continue;
                    };
                    let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
                    if is_post && field.ty.is_reference() {
                        SiteResolved::BoxedPostop {
                            member_owner: field.owner,
                            member_name: field.name,
                            member_desc: field.ty.descriptor(),
                            member_ty: field.ty,
                            member_static: field.flags & ACC_STATIC != 0,
                            op,
                        }
                    } else {
                        let acode = match op {
                            UnaryOp::PreInc => 5,
                            UnaryOp::PreDec => 7,
                            UnaryOp::PostInc => 9,
                            UnaryOp::PostDec => 11,
                            _ => continue,
                        };
                        SiteResolved::One {
                            member_owner: field.owner,
                            member_name: field.name,
                            member_desc: field.ty.descriptor(),
                            member_ty: field.ty,
                            member_static: field.flags & ACC_STATIC != 0,
                            kind: AccessorKind::FieldIncDec(op),
                            acode,
                            extra_params: Vec::new(),
                        }
                    }
                }
                SuperSiteKind::MethodCall { arg_count } => {
                    let Some((owner, desc, params, return_ty, is_static)) =
                        self.accessor_method_info(&lookup, &site.name, arg_count)
                    else {
                        continue;
                    };
                    SiteResolved::One {
                        member_owner: owner,
                        member_name: site.name.clone(),
                        member_desc: desc,
                        member_ty: return_ty,
                        member_static: is_static,
                        kind: AccessorKind::MethodCall,
                        acode: 1,
                        extra_params: params,
                    }
                }
            };
            let make_one =
                |member_owner: String,
                 member_name: String,
                 member_desc: String,
                 member_ty: JType,
                 member_static: bool,
                 kind: AccessorKind,
                 acode: u8,
                 extra_params: Vec<JType>,
                 next_anum: &mut usize,
                 reused_nums: &mut BTreeMap<(String, String, String, String, bool), usize>,
                 additions: &mut Vec<(String, MethodDecl)>,
                 generated_methods: &mut BTreeMap<(String, String), bool>|
                 -> QualifiedSuperAccessor {
                    let is_method = matches!(kind, AccessorKind::MethodCall);
                    let anum = if member_owner != target_internal {
                        let value = *next_anum;
                        *next_anum += 1;
                        value
                    } else {
                        let key = (
                            target_internal.clone(),
                            member_owner.clone(),
                            member_name.clone(),
                            member_desc.clone(),
                            is_method,
                        );
                        match reused_nums.get(&key) {
                            Some(&value) => value,
                            None => {
                                let value = *next_anum;
                                *next_anum += 1;
                                reused_nums.insert(key, value);
                                value
                            }
                        }
                    };
                    let accessor_name =
                        alloc::format!("access${}{}{}", anum, acode / 10, acode % 10);
                    let mut params = Vec::new();
                    if !member_static {
                        params.push(JType::Object(target_internal.clone()));
                    }
                    params.extend(extra_params);
                    let accessor = QualifiedSuperAccessor {
                        acc_owner: target_internal.clone(),
                        name: accessor_name.clone(),
                        descriptor: make_method_desc(&params, &member_ty),
                        params,
                        return_ty: member_ty.clone(),
                        has_receiver: !member_static,
                    };
                    let mut flags = ACC_STATIC | ACC_SYNTHETIC;
                    if target_class.flags & ACC_INTERFACE != 0 {
                        flags |= 0x0001;
                    }
                    let method_params = accessor
                        .params
                        .iter()
                        .map(|ty| Param {
                            name: String::new(),
                            ty: ty.clone(),
                            synthetic: false,
                            synthetic_flags: 0,
                            param_flags: 0,
                            annotations: Vec::new(),
                            invisible_annotations: Vec::new(),
                        })
                        .collect();
                    let method = MethodDecl {
                        name: accessor_name.clone(),
                        flags,
                        return_ty: member_ty.clone(),
                        params: method_params,
                        body: None,
                        line: target_class.line,
                        closing_line: target_class.line,
                        is_constructor: false,
                        synthetic_default: false,
                        descriptor: accessor.descriptor.clone(),
                        signature: None,
                        throws: Vec::new(),
                        annotations: Vec::new(),
                        invisible_annotations: Vec::new(),
                        deprecated: false,
                        annotation_default: None,
                        enum_synthetic: 0,
                        bridge: None,
                        accessor: Some(AccessorInfo {
                            acc_owner: target_internal.clone(),
                            member_owner,
                            member_name,
                            member_desc,
                            member_ty,
                            member_static,
                            kind,
                        }),
                    };
                    let key = (target_internal.clone(), accessor_name);
                    if generated_methods.insert(key, true).is_none() {
                        additions.push((target_internal.clone(), method));
                    }
                    accessor
                };
            let mut site_accessors = Vec::new();
            match resolved {
                SiteResolved::One {
                    member_owner,
                    member_name,
                    member_desc,
                    member_ty,
                    member_static,
                    kind,
                    acode,
                    extra_params,
                } => {
                    let accessor = make_one(
                        member_owner,
                        member_name,
                        member_desc,
                        member_ty,
                        member_static,
                        kind,
                        acode,
                        extra_params,
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    site_accessors.push(accessor);
                }
                SiteResolved::BoxedPostop {
                    member_owner,
                    member_name,
                    member_desc,
                    member_ty,
                    member_static,
                    op,
                } => {
                    let get1 = make_one(
                        member_owner.clone(),
                        member_name.clone(),
                        member_desc.clone(),
                        member_ty.clone(),
                        member_static,
                        AccessorKind::FieldGet,
                        1,
                        Vec::new(),
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    let set = make_one(
                        member_owner.clone(),
                        member_name.clone(),
                        member_desc.clone(),
                        member_ty.clone(),
                        member_static,
                        AccessorKind::FieldAssign,
                        3,
                        alloc::vec![member_ty.clone()],
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    let get2 = make_one(
                        member_owner,
                        member_name,
                        member_desc,
                        member_ty,
                        member_static,
                        AccessorKind::FieldGet,
                        1,
                        Vec::new(),
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    let _ = op;
                    site_accessors.push(get1);
                    site_accessors.push(set);
                    site_accessors.push(get2);
                }
            }
            site_map.insert(site.site_id, site_accessors);
        }
        for (class_name, method) in additions {
            if let Some(&position) = self.index.get(&class_name) {
                self.classes[position].methods.push(method);
            }
        }
        self.qualified_super_accessors = site_map;
    }

    pub(crate) fn classes_slice(&self) -> &[ClassDecl] {
        &self.classes
    }

    pub(crate) fn top_root(&self, internal: &str) -> String {
        self.roots
            .get(internal)
            .cloned()
            .unwrap_or_else(|| internal.to_string())
    }

    pub(crate) fn is_enum_type(&self, internal: &str) -> bool {
        if let Some(class) = self.class_by_internal(internal) {
            return class.flags & ACC_ENUM != 0;
        }
        crate::jdk_lookup::class_info(internal)
            .is_some_and(|info| info.super_name == "java/lang/Enum")
    }

    fn ensure_enum_map(
        &self,
        class_internal: &str,
        enum_name: &str,
        line: u32,
    ) -> (String, String) {
        let root = self.top_root(class_internal);
        let mut state = self.enum_switches.borrow_mut();
        let helper = state.entry(root.clone()).or_insert_with(|| {
            let mut suffix = 1u32;
            let class_name = loop {
                let candidate = format!("{root}${suffix}");
                if !self.index.contains_key(&candidate)
                    && !self.classes.iter().any(|c| c.internal_name == candidate)
                {
                    break candidate;
                }
                suffix += 1;
            };
            EnumSwitchHelperState {
                class_name,
                maps: Vec::new(),
            }
        });
        if let Some(map) = helper.maps.iter().find(|m| m.enum_name == enum_name) {
            return (helper.class_name.clone(), map.field_name.clone());
        }
        let field_name = format!("$SwitchMap${}", enum_name.replace('/', "$"));
        helper.maps.push(EnumSwitchMapState {
            enum_name: enum_name.to_string(),
            field_name: field_name.clone(),
            constants: Vec::new(),
            line,
        });
        (helper.class_name.clone(), field_name)
    }

    pub(crate) fn enum_switch_for(
        &self,
        class_internal: &str,
        enum_name: &str,
        line: u32,
    ) -> (String, String) {
        self.ensure_enum_map(class_internal, enum_name, line)
    }

    pub(crate) fn enum_switch_case_value(
        &self,
        class_internal: &str,
        enum_name: &str,
        constant: &str,
    ) -> i32 {
        let root = self.top_root(class_internal);
        let (_, _) = self.ensure_enum_map(class_internal, enum_name, 0);
        let mut state = self.enum_switches.borrow_mut();
        let helper = state.get_mut(&root).expect("enum helper");
        let map = helper
            .maps
            .iter_mut()
            .find(|map| map.enum_name == enum_name)
            .expect("enum map");
        if let Some((_, value)) = map.constants.iter().find(|(name, _)| name == constant) {
            return *value;
        }
        let value = map.constants.len() as i32 + 1;
        map.constants.push((constant.to_string(), value));
        value
    }

    pub(crate) fn materialize_enum_helpers(&mut self) -> Vec<(String, String)> {
        let state = self.enum_switches.borrow().clone();
        let mut roots_needing_recompile = Vec::new();
        if state.is_empty() {
            return roots_needing_recompile;
        }
        for (root, helper_state) in state.iter() {
            if helper_state.maps.is_empty() {
                continue;
            }
            let Some(template) = self.class_by_internal(root).cloned() else {
                continue;
            };
            let mut helper = template;
            helper.name = String::new();
            helper.internal_name = helper_state.class_name.clone();
            helper.flags = ACC_SUPER | ACC_SYNTHETIC;
            helper.super_name = "java/lang/Object".into();
            helper.interfaces = Vec::new();
            helper.fields = helper_state
                .maps
                .iter()
                .map(|map| FieldDecl {
                    name: map.field_name.clone(),
                    ty: JType::Array(alloc::boxed::Box::new(JType::Int)),
                    flags: ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
                    constant: None,
                    constant_init: None,
                    signature: None,
                    annotations: Vec::new(),
                    invisible_annotations: Vec::new(),
                    deprecated: false,
                })
                .collect();
            helper.methods = Vec::new();
            helper.static_init = Vec::new();
            helper.instance_init = Vec::new();
            let first_line = helper_state.maps.first().map_or(1, |map| map.line);
            helper.line = first_line;
            helper.start_line = first_line;
            helper.signature = None;
            helper.annotations = Vec::new();
            helper.invisible_annotations = Vec::new();
            helper.deprecated = false;
            helper.outer = Some(root.clone());
            helper.outer_field = None;
            helper.needs_outer_field = false;
            helper.inner_name = Some(String::new());
            helper.inner_flags = ACC_STATIC | ACC_SYNTHETIC;
            helper.nest_host = Some(root.clone());
            helper.nest_members = Vec::new();
            helper.enum_constants = Vec::new();
            helper.has_assertions = false;
            helper.assertions_disabled_owner = None;
            helper.assertions_status_class = None;
            helper.is_local = true;
            helper.enclosing_method = Some((root.clone(), String::new(), String::new()));
            helper.enum_switch_maps = helper_state
                .maps
                .iter()
                .map(|map| EnumSwitchMapInfo {
                    enum_name: map.enum_name.clone(),
                    field_name: map.field_name.clone(),
                    constants: map.constants.clone(),
                    line: map.line,
                })
                .collect();
            helper.captured_vars = Vec::new();
            helper.local_constants = BTreeMap::new();
            if let Some(root_class) = self.class_by_internal_mut(root) {
                if !root_class.nest_members.contains(&helper.internal_name) {
                    root_class
                        .nest_members
                        .insert(0, helper.internal_name.clone());
                }
            }
            let position = self.classes.len();
            self.index.insert(helper.internal_name.clone(), position);
            self.classes.push(helper);
            roots_needing_recompile.push((root.clone(), helper_state.class_name.clone()));
        }
        roots_needing_recompile
    }

    fn class_by_internal_mut(&mut self, name: &str) -> Option<&mut ClassDecl> {
        let position = *self.index.get(name)?;
        self.classes.get_mut(position)
    }

    pub(crate) fn class_by_internal(&self, name: &str) -> Option<&ClassDecl> {
        self.index
            .get(name)
            .map(|&position| &self.classes[position])
    }

    pub(crate) fn class_by_name(&self, name: &str) -> Option<&ClassDecl> {
        if let Some(class) = self.class_by_internal(name) {
            return Some(class);
        }
        self.classes.iter().find(|class| class.name == name)
    }

    pub(crate) fn resolve_field(&self, class_name: &str, field_name: &str) -> Option<FieldInfo> {
        let mut current = Some(class_name.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let class = self.class_by_internal(&name)?;
            if let Some(field) = class.fields.iter().find(|field| field.name == field_name) {
                return Some(FieldInfo {
                    owner: class.internal_name.clone(),
                    name: field.name.clone(),
                    ty: field.ty.clone(),
                    flags: field.flags,
                    constant: field.constant.clone(),
                });
            }
            current = Some(class.super_name.clone());
        }
        None
    }

    pub(crate) fn resolve_method(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        self.resolve_method_for(class_name, method_name, args, None)
    }

    pub(crate) fn resolve_method_for(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
        caller: Option<&str>,
    ) -> Option<MethodInfo> {
        let mut queue: Vec<String> = alloc::vec![class_name.to_string()];
        let mut visited: Vec<String> = Vec::new();
        let mut class_methods: Vec<&MethodDecl> = Vec::new();
        let mut interface_methods: Vec<&MethodDecl> = Vec::new();
        while let Some(name) = queue.pop() {
            if visited.contains(&name) {
                continue;
            }
            visited.push(name.clone());
            let Some(class) = self.class_by_internal(&name) else {
                continue;
            };
            let is_start_class = name == class_name;
            let class_is_interface = class.flags & ACC_INTERFACE != 0;
            let bucket = if class_is_interface {
                &mut interface_methods
            } else {
                &mut class_methods
            };
            for method in &class.methods {
                let private_inaccessible = method.flags & ACC_PRIVATE != 0
                    && caller.is_some_and(|caller_class| {
                        caller_class != name && self.top_root(caller_class) != self.top_root(&name)
                    });
                if !method.is_constructor
                    && method.bridge.is_none()
                    && method.name == method_name
                    && !private_inaccessible
                    && (is_start_class || method.flags & ACC_PRIVATE == 0)
                    && !(!is_start_class
                        && (class_is_interface || class.flags & ACC_INTERFACE != 0)
                        && method.flags & ACC_STATIC != 0)
                    && !bucket.iter().any(|existing| {
                        existing.name == method.name && existing.descriptor == method.descriptor
                    })
                {
                    bucket.push(method);
                }
            }
            for interface in class.interfaces.iter().rev() {
                queue.push(interface.clone());
            }
            if class.super_name != "java/lang/Object" {
                queue.push(class.super_name.clone());
            }
        }
        let mut methods = class_methods.clone();
        for interface_method in interface_methods {
            let superseded = class_methods.iter().any(|class_method| {
                class_method_overrides_interface(class_method, interface_method, &self.classes)
            });
            if !superseded {
                methods.push(interface_method);
            }
        }
        if methods.is_empty() {
            return None;
        }
        pick_overload_from(
            &methods,
            class_name,
            method_name,
            args,
            false,
            &self.classes,
        )
    }

    pub(crate) fn resolve_constructor(
        &self,
        class_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        let class = self.class_by_internal(class_name)?;
        pick_overload(
            &class.internal_name,
            class,
            "<init>",
            args,
            true,
            &self.classes,
        )
    }
}

fn find_class<'a>(classes: &'a [ClassDecl], name: &str) -> Option<&'a ClassDecl> {
    classes.iter().find(|class| class.internal_name == name)
}

pub(crate) fn is_subtype(sub: &JType, sup: &JType, classes: &[ClassDecl]) -> bool {
    if sub == sup {
        return true;
    }
    match (sub, sup) {
        (JType::Object(_), JType::Object(name)) if name == "java/lang/Object" => true,
        (JType::Array(_), JType::Object(name)) => {
            name == "java/lang/Object"
                || name == "java/lang/Cloneable"
                || name == "java/io/Serializable"
        }
        (JType::Object(name), JType::Object(sup_name)) => {
            let mut stack = alloc::vec![name.clone()];
            let mut guard = 0;
            while let Some(current_name) = stack.pop() {
                guard += 1;
                if guard > 1000 {
                    break;
                }
                if &current_name == sup_name {
                    return true;
                }
                if let Some(class) = find_class(classes, &current_name) {
                    if &class.super_name != "java/lang/Object" {
                        stack.push(class.super_name.clone());
                    } else if sup_name == "java/lang/Object" {
                        return true;
                    }
                    stack.extend(class.interfaces.iter().cloned());
                } else if let Some(info) = crate::jdk_lookup::class_info(&current_name) {
                    if !info.super_name.is_empty() {
                        stack.push(info.super_name.to_string());
                    }
                    stack.extend(info.interfaces.iter().map(|item| (*item).to_string()));
                }
            }
            false
        }
        (JType::Array(a), JType::Array(b)) => is_subtype(a, b, classes),
        (JType::Null, other) => other.is_reference(),
        (JType::Byte, JType::Short | JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Int, JType::Long | JType::Float | JType::Double)
        | (JType::Long, JType::Float | JType::Double)
        | (JType::Float, JType::Double) => true,
        _ => false,
    }
}

fn collect_interface_methods(
    interface_name: &str,
    classes: &[ClassDecl],
    out: &mut Vec<MethodDecl>,
    visited: &mut Vec<String>,
) {
    if visited.contains(&interface_name.to_string()) {
        return;
    }
    visited.push(interface_name.to_string());
    if let Some(interface) = find_class(classes, interface_name) {
        for method in &interface.methods {
            if !method.is_constructor && method.flags & ACC_STATIC == 0 {
                out.push(method.clone());
            }
        }
        for parent in &interface.interfaces {
            collect_interface_methods(parent, classes, out, visited);
        }
        return;
    }
    if let Some(info) = crate::jdk_lookup::class_info(interface_name) {
        for sig in crate::jdk_lookup::methods_of(interface_name) {
            if sig.name != "<init>" && !sig.is_static {
                out.push(jdk_method_decl(sig));
            }
        }
        for parent in info.interfaces {
            collect_interface_methods(parent, classes, out, visited);
        }
    }
}

fn jdk_method_decl(sig: &crate::jdk_lookup::MethodSig) -> MethodDecl {
    let mut flags: u16 = if sig.is_static { ACC_STATIC } else { 0x0001 };
    if sig.is_abstract {
        flags |= 0x0400;
    }
    let params = jtypes_from_descriptor(sig.params)
        .into_iter()
        .map(|ty| Param {
            name: String::new(),
            ty,
            synthetic: true,
            synthetic_flags: 0x1000,
            param_flags: 0,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
        })
        .collect();
    let throws = sig
        .throws
        .split(',')
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .collect();
    MethodDecl {
        name: sig.name.to_string(),
        flags,
        return_ty: jtype_from_descriptor(sig.ret),
        params,
        body: None,
        line: 0,
        closing_line: 0,
        is_constructor: sig.name == "<init>",
        synthetic_default: false,
        descriptor: format!("({}){}", sig.params, sig.ret),
        signature: None,
        throws,
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: None,
        accessor: None,
    }
}

fn method_compatible(bridge: &MethodDecl, target: &MethodDecl, classes: &[ClassDecl]) -> bool {
    if bridge.name != target.name || bridge.params.len() != target.params.len() {
        return false;
    }
    if bridge.flags & ACC_STATIC != 0 || target.flags & ACC_STATIC != 0 {
        return false;
    }
    if target.flags & ACC_PRIVATE != 0 {
        return false;
    }
    let params_ok = bridge
        .params
        .iter()
        .zip(&target.params)
        .all(|(super_param, sub_param)| {
            if super_param.ty == sub_param.ty {
                true
            } else if super_param.ty.is_reference() && sub_param.ty.is_reference() {
                is_subtype(&sub_param.ty, &super_param.ty, classes)
            } else {
                false
            }
        });
    if !params_ok {
        return false;
    }
    if bridge.return_ty == JType::Void || target.return_ty == JType::Void {
        return bridge.return_ty == target.return_ty;
    }
    if bridge.return_ty == target.return_ty {
        true
    } else if bridge.return_ty.is_reference() && target.return_ty.is_reference() {
        is_subtype(&target.return_ty, &bridge.return_ty, classes)
    } else {
        false
    }
}

fn make_bridge(
    class: &ClassDecl,
    super_method: &MethodDecl,
    target: &MethodDecl,
    target_owner: String,
    is_special: bool,
    classes: &[ClassDecl],
) -> MethodDecl {
    let mut flags = target.flags & 0x0007;
    if flags == 0 {
        flags = super_method.flags & 0x0007;
    }
    flags |= ACC_BRIDGE | ACC_SYNTHETIC;
    let params = super_method
        .params
        .iter()
        .map(|param| Param {
            name: String::new(),
            ty: param.ty.clone(),
            synthetic: true,
            synthetic_flags: 0x1000,
            param_flags: 0,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
        })
        .collect();
    let return_cast = if super_method.return_ty != target.return_ty
        && super_method.return_ty.is_reference()
        && target.return_ty.is_reference()
        && !is_subtype(&target.return_ty, &super_method.return_ty, classes)
    {
        Some(super_method.return_ty.clone())
    } else {
        None
    };
    MethodDecl {
        name: super_method.name.clone(),
        flags,
        return_ty: super_method.return_ty.clone(),
        params,
        body: None,
        line: class.line,
        closing_line: class.line,
        is_constructor: false,
        synthetic_default: false,
        descriptor: super_method.descriptor.clone(),
        signature: None,
        throws: super_method.throws.clone(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: Some(BridgeInfo {
            target_owner,
            target_name: target.name.clone(),
            target_desc: target.descriptor.clone(),
            target_params: target.params.iter().map(|param| param.ty.clone()).collect(),
            target_return_ty: target.return_ty.clone(),
            return_cast,
            is_special,
        }),
        accessor: None,
    }
}

fn make_accessibility_bridge(
    class: &ClassDecl,
    super_method: &MethodDecl,
    target_owner: String,
) -> MethodDecl {
    let mut flags = super_method.flags & 0x0007;
    if flags == 0 {
        flags = 0x0001;
    }
    flags |= ACC_BRIDGE | ACC_SYNTHETIC;
    let params = super_method
        .params
        .iter()
        .map(|param| Param {
            name: String::new(),
            ty: param.ty.clone(),
            synthetic: false,
            synthetic_flags: 0,
            param_flags: 0,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
        })
        .collect();
    MethodDecl {
        name: super_method.name.clone(),
        flags,
        return_ty: super_method.return_ty.clone(),
        params,
        body: None,
        line: class.line,
        closing_line: class.line,
        is_constructor: false,
        synthetic_default: false,
        descriptor: super_method.descriptor.clone(),
        signature: None,
        throws: super_method.throws.clone(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: Some(BridgeInfo {
            target_owner,
            target_name: super_method.name.clone(),
            target_desc: super_method.descriptor.clone(),
            target_params: super_method
                .params
                .iter()
                .map(|param| param.ty.clone())
                .collect(),
            target_return_ty: super_method.return_ty.clone(),
            return_cast: None,
            is_special: true,
        }),
        accessor: None,
    }
}

fn class_method_overrides_interface(
    class_method: &MethodDecl,
    interface_method: &MethodDecl,
    classes: &[ClassDecl],
) -> bool {
    if class_method.name != interface_method.name
        || class_method.params.len() != interface_method.params.len()
        || class_method.flags & ACC_STATIC != 0
        || class_method.flags & ACC_PRIVATE != 0
    {
        return false;
    }
    if !class_method
        .params
        .iter()
        .zip(&interface_method.params)
        .all(|(left, right)| left.ty == right.ty)
    {
        return false;
    }
    if class_method.return_ty == interface_method.return_ty {
        return true;
    }
    if class_method.return_ty.is_reference() && interface_method.return_ty.is_reference() {
        return is_subtype(
            &class_method.return_ty,
            &interface_method.return_ty,
            classes,
        );
    }
    false
}

fn method_compatible_inherited(
    bridge: &MethodDecl,
    target: &MethodDecl,
    classes: &[ClassDecl],
) -> bool {
    if bridge.name != target.name || bridge.params.len() != target.params.len() {
        return false;
    }
    if bridge.flags & ACC_STATIC != 0
        || target.flags & ACC_STATIC != 0
        || target.flags & ACC_PRIVATE != 0
    {
        return false;
    }
    let params_ok = bridge.params.iter().zip(&target.params).all(|(bp, tp)| {
        if bp.ty == tp.ty {
            true
        } else if bp.ty.is_reference() && tp.ty.is_reference() {
            is_subtype(&bp.ty, &tp.ty, classes) || is_subtype(&tp.ty, &bp.ty, classes)
        } else {
            false
        }
    });
    if !params_ok {
        return false;
    }
    if bridge.return_ty == JType::Void || target.return_ty == JType::Void {
        return bridge.return_ty == target.return_ty;
    }
    if bridge.return_ty == target.return_ty {
        true
    } else if bridge.return_ty.is_reference() && target.return_ty.is_reference() {
        is_subtype(&target.return_ty, &bridge.return_ty, classes)
            || is_subtype(&bridge.return_ty, &target.return_ty, classes)
    } else {
        false
    }
}

fn superclass_satisfies(
    parent: &ClassDecl,
    interface_method: &MethodDecl,
    classes: &[ClassDecl],
) -> bool {
    if parent.methods.iter().any(|method| {
        method.name == interface_method.name && method.descriptor == interface_method.descriptor
    }) {
        return true;
    }
    let mut parent_interfaces = Vec::new();
    let mut visited = Vec::new();
    for interface in &parent.interfaces {
        collect_interface_methods(interface, classes, &mut parent_interfaces, &mut visited);
    }
    let has_interface_method = parent_interfaces.iter().any(|method| {
        method.name == interface_method.name && method.descriptor == interface_method.descriptor
    });
    has_interface_method
        && parent
            .methods
            .iter()
            .any(|candidate| method_compatible_inherited(interface_method, candidate, classes))
}

fn compute_bridges(class: &ClassDecl, classes: &[ClassDecl]) -> Vec<MethodDecl> {
    let is_interface = class.flags & ACC_INTERFACE != 0;
    let mut super_methods: Vec<MethodDecl> = Vec::new();
    let mut superclasses: Vec<ClassDecl> = Vec::new();
    let mut current = class.super_name.clone();
    let mut guard = 0;
    let mut extra_interfaces: Vec<String> = Vec::new();
    while current != "java/lang/Object" && guard < 32 {
        guard += 1;
        if let Some(parent) = find_class(classes, &current) {
            superclasses.push(parent.clone());
            extra_interfaces.extend(parent.interfaces.iter().cloned());
            for method in &parent.methods {
                if !method.is_constructor && method.flags & ACC_STATIC == 0 {
                    super_methods.push(method.clone());
                }
            }
            current = parent.super_name.clone();
        } else if let Some(info) = crate::jdk_lookup::class_info(&current) {
            extra_interfaces.extend(info.interfaces.iter().map(|value| (*value).to_string()));
            for sig in crate::jdk_lookup::methods_of(&current) {
                if sig.name != "<init>" && !sig.is_static {
                    super_methods.push(jdk_method_decl(sig));
                }
            }
            current = info.super_name.to_string();
        } else {
            break;
        }
    }
    let mut interfaces: Vec<String> = Vec::new();
    let mut cursor = Some(class.clone());
    let mut visited_classes = Vec::new();
    while let Some(entry) = cursor {
        if visited_classes.contains(&entry.internal_name) {
            break;
        }
        visited_classes.push(entry.internal_name.clone());
        interfaces.extend(entry.interfaces.iter().cloned());
        cursor = find_class(classes, &entry.super_name).cloned();
    }
    interfaces.extend(extra_interfaces);
    let mut interface_methods = Vec::new();
    let mut visited_interfaces = Vec::new();
    for interface in &interfaces {
        collect_interface_methods(
            interface,
            classes,
            &mut interface_methods,
            &mut visited_interfaces,
        );
    }
    let mut abstract_super_methods: Vec<MethodDecl> = Vec::new();
    for parent in &superclasses {
        for method in &parent.methods {
            if !method.is_constructor
                && method.flags & ACC_STATIC == 0
                && method.flags & 0x0400 != 0
            {
                abstract_super_methods.push(method.clone());
            }
        }
    }
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut declared_groups: Vec<Vec<MethodDecl>> = Vec::new();
    let mut inherited_bridges: Vec<MethodDecl> = Vec::new();
    let declared: Vec<MethodDecl> = class
        .methods
        .iter()
        .filter(|method| !method.is_constructor && method.bridge.is_none())
        .cloned()
        .collect();
    for target in &declared {
        let mut group = Vec::new();
        for super_method in super_methods.iter().chain(interface_methods.iter()) {
            if super_method.descriptor == target.descriptor {
                continue;
            }
            if method_compatible(super_method, target, classes) {
                let key = (super_method.name.clone(), super_method.descriptor.clone());
                if !seen.contains(&key) {
                    seen.push(key);
                    group.push(make_bridge(
                        class,
                        super_method,
                        target,
                        class.internal_name.clone(),
                        false,
                        classes,
                    ));
                }
            }
        }
        if !group.is_empty() {
            declared_groups.push(group);
        }
    }
    for super_method in &interface_methods {
        if is_interface || class.flags & 0x0400 != 0 {
            continue;
        }
        if super_method.flags & 0x0400 == 0 {
            continue;
        }
        let already = class.methods.iter().any(|method| {
            method.name == super_method.name && method.descriptor == super_method.descriptor
        });
        if already {
            continue;
        }
        let satisfied_by_super = superclasses
            .iter()
            .any(|parent| superclass_satisfies(parent, super_method, classes));
        if satisfied_by_super {
            continue;
        }
        let mut current = class.super_name.clone();
        let mut guard = 0;
        while current != "java/lang/Object" && guard < 32 {
            guard += 1;
            let Some(parent) = find_class(classes, &current) else {
                break;
            };
            for candidate in &parent.methods {
                if method_compatible_inherited(super_method, candidate, classes) {
                    let key = (super_method.name.clone(), super_method.descriptor.clone());
                    if !seen.contains(&key) {
                        seen.push(key.clone());
                        let generic_super_arg = class.signature.as_ref().is_some_and(|sig| {
                            sig.contains(&format!("L{}<", parent.internal_name))
                        });
                        if generic_super_arg
                            && candidate.flags & ACC_FINAL == 0
                            && candidate.descriptor != super_method.descriptor
                        {
                            let extra_key = (candidate.name.clone(), candidate.descriptor.clone());
                            if !seen.contains(&extra_key) {
                                seen.push(extra_key);
                                inherited_bridges.push(make_bridge(
                                    class,
                                    candidate,
                                    candidate,
                                    parent.internal_name.clone(),
                                    true,
                                    classes,
                                ));
                            }
                        }
                        inherited_bridges.push(make_bridge(
                            class,
                            super_method,
                            candidate,
                            parent.internal_name.clone(),
                            true,
                            classes,
                        ));
                    }
                }
            }
            current = parent.super_name.clone();
        }
    }
    for super_method in &abstract_super_methods {
        if is_interface || class.flags & 0x0400 != 0 {
            continue;
        }
        let class_declares = class.methods.iter().any(|method| {
            method.name == super_method.name && method.descriptor == super_method.descriptor
        });
        if class_declares {
            continue;
        }
        let concrete_already = superclasses.iter().any(|parent| {
            parent.methods.iter().any(|method| {
                method.name == super_method.name
                    && method.descriptor == super_method.descriptor
                    && method.flags & 0x0400 == 0
            })
        });
        if concrete_already {
            continue;
        }
        let mut generated = false;
        for parent in &superclasses {
            for candidate in &parent.methods {
                if candidate.flags & 0x0400 != 0 || candidate.is_constructor {
                    continue;
                }
                if method_compatible_inherited(super_method, candidate, classes) {
                    let key = (super_method.name.clone(), super_method.descriptor.clone());
                    if !seen.contains(&key) {
                        seen.push(key);
                        inherited_bridges.push(make_bridge(
                            class,
                            super_method,
                            candidate,
                            parent.internal_name.clone(),
                            true,
                            classes,
                        ));
                        generated = true;
                    }
                }
            }
            if generated {
                break;
            }
        }
    }
    let mut result: Vec<MethodDecl> = Vec::new();
    for group in declared_groups.into_iter().rev() {
        result.extend(group);
    }
    result.extend(inherited_bridges);
    if class.flags & 0x0001 != 0
        && let Some(parent) = find_class(classes, &class.super_name)
        && parent.flags & 0x0001 == 0
    {
        for method in &parent.methods {
            if method.is_constructor
                || method.flags & (ACC_STATIC | ACC_PRIVATE) != 0
                || method.flags & (0x0001 | 0x0004) == 0
            {
                continue;
            }
            if class.methods.iter().chain(result.iter()).any(|existing| {
                existing.name == method.name && existing.descriptor == method.descriptor
            }) {
                continue;
            }
            result.push(make_accessibility_bridge(
                class,
                method,
                parent.internal_name.clone(),
            ));
        }
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldLookup {
    None,
    Found { is_static: bool },
    Blocked,
}

fn lookup_field_with_hierarchy(
    start_idx: usize,
    name: &str,
    classes: &[ClassDecl],
    depth: usize,
    visited: &mut BTreeSet<String>,
) -> FieldLookup {
    let class = &classes[start_idx];
    if !visited.insert(class.internal_name.clone()) {
        return FieldLookup::None;
    }
    if let Some(field) = class
        .fields
        .iter()
        .find(|field| field.name == name && field.flags & ACC_SYNTHETIC == 0)
    {
        if depth > 0 && field.flags & ACC_PRIVATE != 0 {
            return FieldLookup::Blocked;
        }
        return FieldLookup::Found {
            is_static: field.flags & ACC_STATIC != 0,
        };
    }
    if !class.super_name.is_empty() && class.super_name != "java/lang/Object" {
        if let Some(super_idx) = classes
            .iter()
            .position(|item| item.internal_name == class.super_name)
        {
            match lookup_field_with_hierarchy(super_idx, name, classes, depth + 1, visited) {
                FieldLookup::None => {}
                other => return other,
            }
        }
    }
    for interface in &class.interfaces {
        if let Some(iface_idx) = classes
            .iter()
            .position(|item| item.internal_name == *interface)
        {
            match lookup_field_with_hierarchy(iface_idx, name, classes, depth + 1, visited) {
                FieldLookup::None => {}
                other => return other,
            }
        }
    }
    FieldLookup::None
}

fn lookup_field_start(start_idx: usize, name: &str, classes: &[ClassDecl]) -> FieldLookup {
    let mut visited = BTreeSet::new();
    lookup_field_with_hierarchy(start_idx, name, classes, 0, &mut visited)
}

fn lookup_method_with_hierarchy(
    start_idx: usize,
    name: &str,
    classes: &[ClassDecl],
    depth: usize,
    visited: &mut BTreeSet<String>,
) -> Option<bool> {
    let class = &classes[start_idx];
    if !visited.insert(class.internal_name.clone()) {
        return None;
    }
    for method in &class.methods {
        if method.is_constructor || method.name != name {
            continue;
        }
        if depth > 0 && method.flags & ACC_PRIVATE != 0 {
            return None;
        }
        return Some(method.flags & ACC_STATIC != 0);
    }
    if !class.super_name.is_empty() && class.super_name != "java/lang/Object" {
        if let Some(super_idx) = classes
            .iter()
            .position(|item| item.internal_name == class.super_name)
        {
            if let Some(result) =
                lookup_method_with_hierarchy(super_idx, name, classes, depth + 1, visited)
            {
                return Some(result);
            }
        }
    }
    for interface in &class.interfaces {
        if let Some(iface_idx) = classes
            .iter()
            .position(|item| item.internal_name == *interface)
        {
            if let Some(result) =
                lookup_method_with_hierarchy(iface_idx, name, classes, depth + 1, visited)
            {
                return Some(result);
            }
        }
    }
    None
}

fn lookup_method_start(start_idx: usize, name: &str, classes: &[ClassDecl]) -> Option<bool> {
    let mut visited = BTreeSet::new();
    lookup_method_with_hierarchy(start_idx, name, classes, 0, &mut visited)
}

fn resolve_outer_target(class: &ClassDecl, name: &str, classes: &[ClassDecl]) -> Option<String> {
    if let Some(internal) = crate::model::resolve_type_name(
        &class.imports,
        &class.wildcard_imports,
        &class.package,
        &class.declared,
        name,
    ) {
        if classes
            .iter()
            .any(|candidate| candidate.internal_name == internal)
        {
            return Some(internal);
        }
    }
    let simple = name.rsplit('.').next().unwrap_or(name);
    let mut current = Some(class.internal_name.clone());
    let mut guard = 0;
    while let Some(internal) = current {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(candidate) = classes.iter().find(|c| c.internal_name == internal) else {
            break;
        };
        if candidate.name == simple
            || candidate.internal_name == simple
            || candidate
                .internal_name
                .rsplit('$')
                .next()
                .is_some_and(|last| last == simple)
        {
            return Some(candidate.internal_name.clone());
        }
        current = candidate.outer.clone();
    }
    None
}

#[derive(Clone)]
struct OuterRegion {
    class_idx: usize,
    is_ctor: bool,
    locals: BTreeSet<String>,
}

struct OuterNeedScanner<'a> {
    classes: &'a [ClassDecl],
    needs: Vec<bool>,
}

impl<'a> OuterNeedScanner<'a> {
    fn class_chain(&self, class_idx: usize) -> Vec<String> {
        let mut chain = Vec::new();
        let mut current = self.classes[class_idx].outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            if !self.classes.iter().any(|c| c.internal_name == name) {
                break;
            }
            chain.push(name.clone());
            current = self
                .classes
                .iter()
                .find(|c| c.internal_name == name)
                .and_then(|c| c.outer.clone());
        }
        chain
    }

    fn mark_chain(&mut self, class_idx: usize, target: &str, is_ctor: bool, match_subtype: bool) {
        if target == self.classes[class_idx].internal_name {
            return;
        }
        let chain = self.class_chain(class_idx);
        let mut links = None;
        for (index, candidate) in chain.iter().enumerate() {
            let matched = candidate == target
                || (match_subtype
                    && is_subtype(
                        &JType::Object(candidate.clone()),
                        &JType::Object(target.to_string()),
                        self.classes,
                    ));
            if matched {
                links = Some(index + 1);
                break;
            }
        }
        let Some(link_count) = links else {
            return;
        };
        for link in 0..link_count {
            if is_ctor && link == 0 {
                continue;
            }
            let owner = if link == 0 {
                self.classes[class_idx].internal_name.clone()
            } else {
                chain[link - 1].clone()
            };
            if let Some(owner_idx) = self
                .classes
                .iter()
                .position(|candidate| candidate.internal_name == owner)
            {
                if self.classes[owner_idx].outer_field.is_some() {
                    self.needs[owner_idx] = true;
                }
            }
        }
    }

    fn name_needs_outer(&mut self, region: &OuterRegion, name: &str, is_call: bool) {
        if !is_call && region.locals.contains(name) {
            return;
        }
        let class_idx = region.class_idx;
        if is_call {
            if lookup_method_start(class_idx, name, self.classes).is_some() {
                return;
            }
        } else {
            match lookup_field_start(class_idx, name, self.classes) {
                FieldLookup::Found { .. } => return,
                FieldLookup::Blocked | FieldLookup::None => {}
            }
        }
        let chain = self.class_chain(class_idx);
        for outer_name in chain {
            let Some(outer_idx) = self
                .classes
                .iter()
                .position(|candidate| candidate.internal_name == outer_name)
            else {
                continue;
            };
            if is_call {
                if let Some(is_static) = lookup_method_start(outer_idx, name, self.classes) {
                    if !is_static {
                        self.mark_chain(class_idx, &outer_name, region.is_ctor, false);
                    }
                    return;
                }
            } else {
                match lookup_field_start(outer_idx, name, self.classes) {
                    FieldLookup::Found { is_static } => {
                        if !is_static {
                            self.mark_chain(class_idx, &outer_name, region.is_ctor, false);
                        }
                        return;
                    }
                    FieldLookup::Blocked => return,
                    FieldLookup::None => {}
                }
            }
        }
    }

    fn scan_expr(&mut self, expr: &Expr, region: &OuterRegion) {
        match expr {
            Expr::Name(name, _) => self.name_needs_outer(region, name, false),
            Expr::QualifiedThis(name, _) => {
                if let Some(target) =
                    resolve_outer_target(&self.classes[region.class_idx], name, self.classes)
                {
                    self.mark_chain(region.class_idx, &target, region.is_ctor, false);
                }
            }
            Expr::QualifiedSuper(name, _) => {
                if let Some(target) =
                    resolve_outer_target(&self.classes[region.class_idx], name, self.classes)
                {
                    let class = &self.classes[region.class_idx];
                    let direct_interface = class.interfaces.iter().any(|i| i == &target);
                    if !direct_interface {
                        self.mark_chain(region.class_idx, &target, region.is_ctor, false);
                    }
                }
            }
            Expr::SuperQualifier(qualifier, _) => self.scan_expr(qualifier, region),
            Expr::Field { receiver, .. } => self.scan_expr(receiver, region),
            Expr::Call { callee, args, .. } => {
                match callee.as_ref() {
                    Expr::Name(name, _) => self.name_needs_outer(region, name, true),
                    Expr::This(_) | Expr::Super(_) => {}
                    other => self.scan_expr(other, region),
                }
                for arg in args {
                    self.scan_expr(arg, region);
                }
            }
            Expr::New {
                receiver,
                type_name,
                args,
                ..
            } => {
                if let Some(receiver) = receiver {
                    self.scan_expr(receiver, region);
                } else if let Some(target_idx) = self
                    .classes
                    .iter()
                    .position(|candidate| candidate.internal_name == *type_name)
                {
                    let target_class = &self.classes[target_idx];
                    if target_class.outer_field.is_some()
                        && let Some(outer) = target_class.outer.clone()
                        && outer != self.classes[region.class_idx].internal_name
                    {
                        let is_local = target_class.is_local;
                        self.mark_chain(region.class_idx, &outer, region.is_ctor, !is_local);
                    }
                }
                for arg in args {
                    self.scan_expr(arg, region);
                }
            }
            Expr::NewArray { dims, init, .. } => {
                for dim in dims.iter().flatten() {
                    self.scan_expr(dim, region);
                }
                if let Some(init) = init {
                    for item in init {
                        self.scan_expr(item, region);
                    }
                }
            }
            Expr::ArrayAccess { array, index, .. } => {
                self.scan_expr(array, region);
                self.scan_expr(index, region);
            }
            Expr::ArrayInit { elements, .. } => {
                for element in elements {
                    self.scan_expr(element, region);
                }
            }
            Expr::Instanceof { value, .. } => self.scan_expr(value, region),
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => self.scan_expr(expr, region),
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_expr(lhs, region);
                self.scan_expr(rhs, region);
            }
            Expr::Assign { lhs, rhs, .. } => {
                self.scan_expr(lhs, region);
                self.scan_expr(rhs, region);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr(cond, region);
                self.scan_expr(then_expr, region);
                self.scan_expr(else_expr, region);
            }
            Expr::This(_)
            | Expr::Super(_)
            | Expr::IntLit(..)
            | Expr::LongLit(..)
            | Expr::FloatLit(..)
            | Expr::DoubleLit(..)
            | Expr::CharLit(..)
            | Expr::BoolLit(..)
            | Expr::StringLit(..)
            | Expr::NullLit(_)
            | Expr::ClassLit { .. } => {}
        }
    }

    fn scan_block(&mut self, block: &Block, region: &OuterRegion) {
        for statement in &block.statements {
            self.scan_stmt(statement, region);
        }
    }

    fn scan_stmt(&mut self, statement: &Stmt, region: &OuterRegion) {
        match statement {
            Stmt::Block(block) => self.scan_block(block, region),
            Stmt::LocalVar { declarations, .. } => {
                for declaration in declarations {
                    if let Some(init) = &declaration.init {
                        self.scan_expr(init, region);
                    }
                }
            }
            Stmt::Expr { expr, .. } => self.scan_expr(expr, region),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.scan_expr(value, region);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_expr(cond, region);
                self.scan_stmt(then_branch, region);
                if let Some(else_branch) = else_branch {
                    self.scan_stmt(else_branch, region);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.scan_expr(cond, region);
                self.scan_stmt(body, region);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.scan_stmt(body, region);
                self.scan_expr(cond, region);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                for statement in init {
                    self.scan_stmt(statement, region);
                }
                if let Some(cond) = cond {
                    self.scan_expr(cond, region);
                }
                for expr in update {
                    self.scan_expr(expr, region);
                }
                self.scan_stmt(body, region);
            }
            Stmt::EnhancedFor { iterable, body, .. } => {
                self.scan_expr(iterable, region);
                self.scan_stmt(body, region);
            }
            Stmt::Throw { value, .. } => self.scan_expr(value, region),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                ..
            } => {
                for resource in resources {
                    if let Some(init) = &resource.init {
                        self.scan_expr(init, region);
                    }
                }
                self.scan_block(body, region);
                for catch in catches {
                    self.scan_block(&catch.body, region);
                }
                if let Some(finally) = finally {
                    self.scan_block(finally, region);
                }
            }
            Stmt::Switch {
                selector, cases, ..
            } => {
                self.scan_expr(selector, region);
                for case in cases {
                    for label in case.labels.iter().flatten() {
                        self.scan_expr(label, region);
                    }
                    for statement in &case.statements {
                        self.scan_stmt(statement, region);
                    }
                }
            }
            Stmt::Assert { cond, message, .. } => {
                self.scan_expr(cond, region);
                if let Some(message) = message {
                    self.scan_expr(message, region);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
        }
    }
}

fn analyze_outer_field_needs(classes: &[ClassDecl]) -> Vec<bool> {
    let mut needs: Vec<bool> = classes
        .iter()
        .map(|class| {
            is_subtype(
                &JType::Object(class.internal_name.clone()),
                &JType::Object("java/io/Serializable".into()),
                classes,
            )
        })
        .collect();
    {
        let mut scanner = OuterNeedScanner { classes, needs };
        for class_idx in 0..classes.len() {
            let class = &classes[class_idx];
            for item in class.static_init.iter().chain(class.instance_init.iter()) {
                match item {
                    InitItem::Field { expr, .. } => {
                        let region = OuterRegion {
                            class_idx,
                            is_ctor: false,
                            locals: BTreeSet::new(),
                        };
                        scanner.scan_expr(expr, &region);
                    }
                    InitItem::Block(block) => {
                        let mut locals = BTreeSet::new();
                        let mut infos = Vec::new();
                        collect_local_binding_infos_block(block, &mut infos);
                        for (name, _, _) in infos {
                            locals.insert(name);
                        }
                        let region = OuterRegion {
                            class_idx,
                            is_ctor: false,
                            locals,
                        };
                        scanner.scan_block(block, &region);
                    }
                }
            }
            for method in &class.methods {
                let mut locals = BTreeSet::new();
                for param in &method.params {
                    if !param.synthetic && !param.name.is_empty() {
                        locals.insert(param.name.clone());
                    }
                }
                if let Some(body) = &method.body {
                    let mut infos = Vec::new();
                    collect_local_binding_infos_block(body, &mut infos);
                    for (name, _, _) in infos {
                        locals.insert(name);
                    }
                }
                let region = OuterRegion {
                    class_idx,
                    is_ctor: method.is_constructor,
                    locals,
                };
                if method.is_constructor {
                    let has_this_call = method.body.as_ref().is_some_and(|body| {
                        body.statements.iter().any(|statement| {
                            matches!(
                                statement,
                                Stmt::Expr {
                                    expr: Expr::Call { callee, .. },
                                    ..
                                } if matches!(callee.as_ref(), Expr::This(_))
                            )
                        })
                    });
                    let has_qualified_super = method.body.as_ref().is_some_and(|body| {
                        body.statements.iter().any(|statement| {
                            matches!(
                                statement,
                                Stmt::Expr {
                                    expr: Expr::Call { callee, .. },
                                    ..
                                } if matches!(
                                    callee.as_ref(),
                                    Expr::SuperQualifier(..) | Expr::QualifiedSuper(..)
                                )
                            )
                        })
                    });
                    if !has_this_call
                        && !has_qualified_super
                        && let Some(super_idx) = classes
                            .iter()
                            .position(|item| item.internal_name == class.super_name)
                    {
                        let super_class = &classes[super_idx];
                        if super_class.outer_field.is_some()
                            && let Some(target) = super_class.outer.clone()
                        {
                            scanner.mark_chain(class_idx, &target, true, true);
                        }
                    }
                }
                if let Some(body) = &method.body {
                    scanner.scan_block(body, &region);
                }
            }
        }
        needs = scanner.needs;
    }
    needs
}

fn pick_overload(
    owner: &str,
    class: &ClassDecl,
    method_name: &str,
    args: &[JType],
    constructor: bool,
    classes: &[ClassDecl],
) -> Option<MethodInfo> {
    let all: Vec<&MethodDecl> = class
        .methods
        .iter()
        .filter(|method| {
            if constructor {
                method.is_constructor
            } else {
                !method.is_constructor && method.name == method_name
            }
        })
        .collect();
    if all.is_empty() {
        return None;
    }
    pick_overload_from(&all, owner, method_name, args, constructor, classes)
}

fn best_return_candidate<'a>(
    matches: Vec<&'a MethodDecl>,
    classes: &[ClassDecl],
) -> Option<&'a MethodDecl> {
    let mut iter = matches.into_iter();
    let mut best = iter.next()?;
    for candidate in iter {
        if is_subtype(&candidate.return_ty, &best.return_ty, classes)
            && !is_subtype(&best.return_ty, &candidate.return_ty, classes)
        {
            best = candidate;
        }
    }
    Some(best)
}

fn wrapper_class_for_primitive(ty: &JType) -> Option<&'static str> {
    match ty {
        JType::Boolean => Some("java/lang/Boolean"),
        JType::Byte => Some("java/lang/Byte"),
        JType::Short => Some("java/lang/Short"),
        JType::Char => Some("java/lang/Character"),
        JType::Int => Some("java/lang/Integer"),
        JType::Long => Some("java/lang/Long"),
        JType::Float => Some("java/lang/Float"),
        JType::Double => Some("java/lang/Double"),
        _ => None,
    }
}

fn primitive_for_wrapper(name: &str) -> Option<JType> {
    Some(match name {
        "java/lang/Boolean" => JType::Boolean,
        "java/lang/Byte" => JType::Byte,
        "java/lang/Short" => JType::Short,
        "java/lang/Character" => JType::Char,
        "java/lang/Integer" => JType::Int,
        "java/lang/Long" => JType::Long,
        "java/lang/Float" => JType::Float,
        "java/lang/Double" => JType::Double,
        _ => return None,
    })
}

pub(crate) fn assignable_with_boxing(from: &JType, to: &JType, classes: &[ClassDecl]) -> bool {
    if is_subtype(from, to, classes) {
        return true;
    }
    if matches!(from, JType::Null) && to.is_reference() {
        return true;
    }
    if let Some(wrapper) = wrapper_class_for_primitive(from) {
        if is_subtype(&JType::Object(wrapper.to_string()), to, classes) {
            return true;
        }
    }
    if let JType::Object(name) = from {
        if let Some(prim) = primitive_for_wrapper(name) {
            if is_subtype(&prim, to, classes) {
                return true;
            }
        }
    }
    false
}

fn expanded_varargs_param(method: &MethodDecl, index: usize) -> JType {
    let fixed = method.params.len().saturating_sub(1);
    if index < fixed {
        method.params[index].ty.clone()
    } else {
        match method.params.last().map(|param| &param.ty) {
            Some(JType::Array(element)) => element.as_ref().clone(),
            Some(other) => other.clone(),
            None => JType::Object("java/lang/Object".into()),
        }
    }
}

fn varargs_more_specific(
    candidate: &MethodDecl,
    other: &MethodDecl,
    arg_count: usize,
    classes: &[ClassDecl],
) -> bool {
    let mut strict = false;
    for index in 0..arg_count {
        let left = expanded_varargs_param(candidate, index);
        let right = expanded_varargs_param(other, index);
        if !assignable_with_boxing(&left, &right, classes) {
            return false;
        }
        if !assignable_with_boxing(&right, &left, classes) {
            strict = true;
        }
    }
    strict
}

fn pick_overload_from(
    all: &[&MethodDecl],
    owner: &str,
    _method_name: &str,
    args: &[JType],
    _constructor: bool,
    classes: &[ClassDecl],
) -> Option<MethodInfo> {
    if all.is_empty() {
        return None;
    }
    let candidates: Vec<&MethodDecl> = all
        .iter()
        .copied()
        .filter(|method| method.params.len() == args.len())
        .collect();
    let program_like_assign = |from: &JType, to: &JType| assignable_with_boxing(from, to, classes);
    let exact = best_return_candidate(
        candidates
            .iter()
            .copied()
            .filter(|method| {
                method
                    .params
                    .iter()
                    .zip(args)
                    .all(|(param, arg)| &param.ty == arg)
            })
            .collect(),
        classes,
    );
    let widening_matches: Vec<&MethodDecl> = candidates
        .iter()
        .copied()
        .filter(|method| {
            method
                .params
                .iter()
                .zip(args)
                .all(|(param, arg)| program_like_assign(arg, &param.ty))
        })
        .collect();
    let widening = if widening_matches.is_empty() {
        None
    } else {
        let specific: Vec<&MethodDecl> = widening_matches
            .iter()
            .copied()
            .filter(|candidate| {
                widening_matches.iter().all(|other| {
                    core::ptr::eq(*candidate, *other)
                        || candidate
                            .params
                            .iter()
                            .zip(&other.params)
                            .all(|(left, right)| {
                                assignable_with_boxing(&left.ty, &right.ty, classes)
                            })
                })
            })
            .collect();
        if specific.is_empty() {
            best_return_candidate(widening_matches, classes)
        } else {
            best_return_candidate(specific, classes)
        }
    };
    let mut varargs_candidates: Vec<&MethodDecl> = Vec::new();
    if exact.is_none() && widening.is_none() {
        for method in all.iter().copied() {
            if method.flags & 0x0080 == 0 || method.params.is_empty() {
                continue;
            }
            let fixed = method.params.len() - 1;
            if args.len() < fixed {
                continue;
            }
            let Some(JType::Array(element)) = method.params.last().map(|param| &param.ty) else {
                continue;
            };
            if !method.params[..fixed]
                .iter()
                .zip(&args[..fixed])
                .all(|(param, arg)| program_like_assign(arg, &param.ty))
            {
                continue;
            }
            let compatible = if args.len() == method.params.len()
                && program_like_assign(&args[fixed], &method.params[fixed].ty)
            {
                true
            } else {
                args[fixed..]
                    .iter()
                    .all(|arg| program_like_assign(arg, element))
            };
            if compatible {
                varargs_candidates.push(method);
            }
        }
    }
    let varargs = if varargs_candidates.is_empty() {
        None
    } else {
        let mut best = varargs_candidates[0];
        for (index, candidate) in varargs_candidates.iter().enumerate().skip(1) {
            let _ = index;
            if varargs_more_specific(candidate, best, args.len(), classes) {
                best = candidate;
            }
        }
        Some(best)
    };
    let selected = exact
        .or(widening)
        .or(varargs)
        .or_else(|| candidates.first().copied())?;
    Some(MethodInfo {
        owner: owner.to_string(),
        name: selected.name.clone(),
        descriptor: selected.descriptor.clone(),
        flags: selected.flags,
        return_ty: selected.return_ty.clone(),
        params: selected
            .params
            .iter()
            .map(|param| param.ty.clone())
            .collect(),
        varargs_generic: selected.flags & crate::model::ACC_VARARGS != 0
            && selected.params.last().is_some_and(|param| {
                matches!(&param.ty, JType::Array(element) if matches!(element.as_ref(), JType::Object(_)))
            })
            && selected.signature.as_ref().is_some_and(|signature| {
                signature.starts_with('<')
                    || signature.contains("TT;")
                    || signature.contains("TE;")
                    || signature.contains("TV;")
            }),
        is_constructor: selected.is_constructor,
    })
}

#[allow(dead_code)]
pub(crate) fn simple_assignable(from: &JType, to: &JType) -> bool {
    if from == to {
        return true;
    }
    if matches!(from, JType::Null) && to.is_reference() {
        return true;
    }
    match (from, to) {
        (JType::Byte, JType::Short | JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Int, JType::Long | JType::Float | JType::Double)
        | (JType::Long, JType::Float | JType::Double)
        | (JType::Float, JType::Double) => true,
        (JType::Object(from), JType::Object(to)) => {
            to == "java/lang/Object" || from == to || crate::jdk_lookup::is_subtype_name(from, to)
        }
        (JType::Array(_), JType::Object(name)) => {
            name == "java/lang/Object"
                || name == "java/lang/Cloneable"
                || name == "java/io/Serializable"
        }
        (JType::Array(a), JType::Array(b)) => simple_assignable(a, b),
        _ => false,
    }
}

fn coerce_field_const(value: ConstValue, ty: &JType) -> Option<ConstValue> {
    match (value, ty) {
        (ConstValue::Integer(value), JType::Boolean) => {
            Some(ConstValue::Integer(i32::from(value != 0)))
        }
        (ConstValue::Integer(value), JType::Byte) => {
            Some(ConstValue::Integer(i32::from(value as i8)))
        }
        (ConstValue::Integer(value), JType::Short) => {
            Some(ConstValue::Integer(i32::from(value as i16)))
        }
        (ConstValue::Integer(value), JType::Char) => {
            Some(ConstValue::Integer(i32::from(value as u16)))
        }
        (ConstValue::Integer(value), JType::Int) => Some(ConstValue::Integer(value)),
        (ConstValue::Integer(value), JType::Long) => Some(ConstValue::Long(i64::from(value))),
        (ConstValue::Integer(value), JType::Float) => {
            Some(ConstValue::Float((value as f32).to_bits()))
        }
        (ConstValue::Integer(value), JType::Double) => {
            Some(ConstValue::Double((value as f64).to_bits()))
        }
        (ConstValue::Long(value), JType::Long) => Some(ConstValue::Long(value)),
        (ConstValue::Long(value), JType::Int) => Some(ConstValue::Integer(value as i32)),
        (ConstValue::Float(bits), JType::Float) => Some(ConstValue::Float(bits)),
        (ConstValue::Double(bits), JType::Double) => Some(ConstValue::Double(bits)),
        (ConstValue::String(value), JType::Object(name)) if name == "java/lang/String" => {
            Some(ConstValue::String(value))
        }
        (other, _) => Some(other),
    }
}

fn expr_dotted_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(name, _) => Some(name.clone()),
        Expr::Field { receiver, name, .. } => {
            let mut base = expr_dotted_name(receiver)?;
            base.push('.');
            base.push_str(name);
            Some(base)
        }
        _ => None,
    }
}

fn resolve_class_in_source(name: &str, class: &ClassDecl, classes: &[ClassDecl]) -> Option<String> {
    if let Some(internal) = class.declared.get(name) {
        return Some(internal.clone());
    }
    if let Some(imported) = class.imports.get(name) {
        let internal = imported.replace('.', "/");
        if classes.iter().any(|item| item.internal_name == internal)
            || crate::jdk_lookup::class_info(&internal).is_some()
        {
            return Some(internal);
        }
    }
    if let Some(found) = classes.iter().find(|item| item.name == name) {
        return Some(found.internal_name.clone());
    }
    let slash = name.replace('.', "/");
    if classes.iter().any(|item| item.internal_name == slash) {
        return Some(slash);
    }
    None
}

fn eval_class_const_local(
    expr: &Expr,
    class: &ClassDecl,
    classes: &[ClassDecl],
) -> Option<ConstValue> {
    match expr {
        Expr::Name(name, _) => {
            if let Some(field) = class.fields.iter().rev().find(|field| &field.name == name) {
                if let Some(constant) = &field.constant {
                    return Some(constant.clone());
                }
            }
            if let Some(owner) = class.static_imports.get(name) {
                let owner_internal = owner.replace('.', "/");
                if let Some(target) = classes
                    .iter()
                    .find(|item| item.internal_name == owner_internal)
                {
                    if let Some(field) = target.fields.iter().find(|field| &field.name == name) {
                        if let Some(constant) = &field.constant {
                            return Some(constant.clone());
                        }
                    }
                }
            }
            None
        }
        Expr::Field { receiver, name, .. } => {
            let dotted = expr_dotted_name(receiver)?;
            let internal = resolve_class_in_source(&dotted, class, classes)?;
            let target = classes.iter().find(|item| item.internal_name == internal)?;
            let field = target.fields.iter().find(|field| &field.name == name)?;
            field.constant.clone()
        }
        Expr::IntLit(value, _) => Some(ConstValue::Integer(*value)),
        Expr::LongLit(value, _) => Some(ConstValue::Long(*value)),
        Expr::FloatLit(bits, _) => Some(ConstValue::Float(*bits)),
        Expr::DoubleLit(bits, _) => Some(ConstValue::Double(*bits)),
        Expr::CharLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::BoolLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::StringLit(value, _) => Some(ConstValue::String(value.clone())),
        Expr::Cast { expr, .. } => eval_class_const_local(expr, class, classes),
        Expr::Unary { op, expr, .. } => match op {
            crate::model::UnaryOp::Plus => eval_class_const_local(expr, class, classes),
            crate::model::UnaryOp::Minus => match eval_class_const_local(expr, class, classes)? {
                ConstValue::Integer(value) => Some(ConstValue::Integer(value.wrapping_neg())),
                ConstValue::Long(value) => Some(ConstValue::Long(value.wrapping_neg())),
                ConstValue::Float(bits) => {
                    Some(ConstValue::Float((-f32::from_bits(bits)).to_bits()))
                }
                ConstValue::Double(bits) => {
                    Some(ConstValue::Double((-f64::from_bits(bits)).to_bits()))
                }
                other => Some(other),
            },
            crate::model::UnaryOp::BitNot => match eval_class_const_local(expr, class, classes)? {
                ConstValue::Integer(value) => Some(ConstValue::Integer(!value)),
                ConstValue::Long(value) => Some(ConstValue::Long(!value)),
                _ => None,
            },
            crate::model::UnaryOp::Not => match eval_class_const_local(expr, class, classes)? {
                ConstValue::Integer(value) => Some(ConstValue::Integer(i32::from(value == 0))),
                ConstValue::Long(value) => Some(ConstValue::Integer(i32::from(value == 0))),
                _ => None,
            },
            _ => None,
        },
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_class_const_local(lhs, class, classes)?;
            let right = eval_class_const_local(rhs, class, classes)?;
            if matches!(op, crate::model::BinOp::Add)
                && (matches!(left, ConstValue::String(_)) || matches!(right, ConstValue::String(_)))
            {
                let ls = match left {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(lhs))?,
                };
                let rs = match right {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(rhs))?,
                };
                return Some(ConstValue::String(format!("{ls}{rs}")));
            }
            if let (Some(l), Some(r)) = (const_to_i64_local(&left), const_to_i64_local(&right)) {
                let l = l as i32;
                let r = r as i32;
                let is_long =
                    matches!(left, ConstValue::Long(_)) || matches!(right, ConstValue::Long(_));
                let value = match op {
                    crate::model::BinOp::Add => l.wrapping_add(r),
                    crate::model::BinOp::Sub => l.wrapping_sub(r),
                    crate::model::BinOp::Mul => l.wrapping_mul(r),
                    crate::model::BinOp::Div if r != 0 => l.wrapping_div(r),
                    crate::model::BinOp::Rem if r != 0 => l.wrapping_rem(r),
                    crate::model::BinOp::And => l & r,
                    crate::model::BinOp::Or => l | r,
                    crate::model::BinOp::Xor => l ^ r,
                    crate::model::BinOp::Shl => l.wrapping_shl(r as u32),
                    crate::model::BinOp::Shr => l.wrapping_shr(r as u32),
                    crate::model::BinOp::Ushr => ((l as u32).wrapping_shr(r as u32)) as i32,
                    crate::model::BinOp::Eq => i32::from(l == r),
                    crate::model::BinOp::Ne => i32::from(l != r),
                    crate::model::BinOp::Lt => i32::from(l < r),
                    crate::model::BinOp::Le => i32::from(l <= r),
                    crate::model::BinOp::Gt => i32::from(l > r),
                    crate::model::BinOp::Ge => i32::from(l >= r),
                    _ => return None,
                };
                if is_long
                    && !matches!(
                        op,
                        crate::model::BinOp::Eq
                            | crate::model::BinOp::Ne
                            | crate::model::BinOp::Lt
                            | crate::model::BinOp::Le
                            | crate::model::BinOp::Gt
                            | crate::model::BinOp::Ge
                    )
                {
                    return Some(ConstValue::Long(i64::from(value)));
                }
                return Some(ConstValue::Integer(value));
            }
            let l = const_to_f64_local(&left)?;
            let r = const_to_f64_local(&right)?;
            let value = match op {
                crate::model::BinOp::Add => l + r,
                crate::model::BinOp::Sub => l - r,
                crate::model::BinOp::Mul => l * r,
                crate::model::BinOp::Div => l / r,
                crate::model::BinOp::Rem => l % r,
                _ => return None,
            };
            if matches!(left, ConstValue::Double(_)) || matches!(right, ConstValue::Double(_)) {
                Some(ConstValue::Double(value.to_bits()))
            } else {
                Some(ConstValue::Float((value as f32).to_bits()))
            }
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            let cond = eval_class_const_local(cond, class, classes)?;
            if const_to_i64_local(&cond)? != 0 {
                eval_class_const_local(then_expr, class, classes)
            } else {
                eval_class_const_local(else_expr, class, classes)
            }
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
enum SuperSiteKind {
    FieldGet,
    FieldSet,
    FieldBinary(AssignOp),
    FieldUnary { op: UnaryOp },
    MethodCall { arg_count: usize },
}

#[derive(Debug, Clone)]
struct SuperAccessSite {
    class: String,
    target: String,
    name: String,
    kind: SuperSiteKind,
    site_id: u32,
}

fn make_method_desc(params: &[JType], return_ty: &JType) -> String {
    let mut desc = String::from("(");
    for param in params {
        desc.push_str(&param.descriptor());
    }
    desc.push(')');
    desc.push_str(&return_ty.descriptor());
    desc
}

pub(crate) fn access_assign_code(ty: JType, op: AssignOp) -> Option<u8> {
    if matches!(
        op,
        AssignOp::ShlAssign | AssignOp::ShrAssign | AssignOp::UshrAssign
    ) {
        return None;
    }
    if op == AssignOp::AddAssign
        && matches!(ty, JType::Object(ref name) if name == "java/lang/String")
    {
        return None;
    }
    let base = match ty {
        JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => 0i32,
        JType::Long => 1,
        JType::Float => 2,
        JType::Double => 3,
        _ => return None,
    };
    let code = match op {
        AssignOp::Assign => 2,
        AssignOp::AddAssign => 12 + base * 2,
        AssignOp::SubAssign => (100 - 96) * 2 + 12 + base * 2,
        AssignOp::MulAssign => (104 - 96) * 2 + 12 + base * 2,
        AssignOp::DivAssign => (108 - 96) * 2 + 12 + base * 2,
        AssignOp::RemAssign => (112 - 96) * 2 + 12 + base * 2,
        AssignOp::AndAssign if base <= 1 => (126 - 96) * 2 + 12 + base * 2,
        AssignOp::OrAssign if base <= 1 => (128 - 96) * 2 + 12 + base * 2,
        AssignOp::XorAssign if base <= 1 => (130 - 96) * 2 + 12 + base * 2,
        _ => return None,
    };
    let code = code + 1;
    if code > 99 { None } else { Some(code as u8) }
}

fn assign_expr_site_ids_expr(expr: &mut Expr, counter: &mut u32) {
    match expr {
        Expr::Field {
            receiver, site_id, ..
        } => {
            *site_id = *counter;
            *counter += 1;
            assign_expr_site_ids_expr(receiver, counter);
        }
        Expr::Call {
            callee,
            args,
            site_id,
            ..
        } => {
            *site_id = *counter;
            *counter += 1;
            assign_expr_site_ids_expr(callee, counter);
            for arg in args {
                assign_expr_site_ids_expr(arg, counter);
            }
        }
        Expr::New { receiver, args, .. } => {
            if let Some(receiver) = receiver {
                assign_expr_site_ids_expr(receiver, counter);
            }
            for arg in args {
                assign_expr_site_ids_expr(arg, counter);
            }
        }
        Expr::NewArray { dims, init, .. } => {
            for dim in dims.iter_mut().flatten() {
                assign_expr_site_ids_expr(dim, counter);
            }
            if let Some(init) = init {
                for item in init {
                    assign_expr_site_ids_expr(item, counter);
                }
            }
        }
        Expr::ArrayAccess { array, index, .. } => {
            assign_expr_site_ids_expr(array, counter);
            assign_expr_site_ids_expr(index, counter);
        }
        Expr::ArrayInit { elements, .. } => {
            for element in elements {
                assign_expr_site_ids_expr(element, counter);
            }
        }
        Expr::Instanceof { value, .. } => assign_expr_site_ids_expr(value, counter),
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
            assign_expr_site_ids_expr(expr, counter)
        }
        Expr::Binary { lhs, rhs, .. } => {
            assign_expr_site_ids_expr(lhs, counter);
            assign_expr_site_ids_expr(rhs, counter);
        }
        Expr::Assign { lhs, rhs, .. } => {
            assign_expr_site_ids_expr(lhs, counter);
            assign_expr_site_ids_expr(rhs, counter);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            assign_expr_site_ids_expr(cond, counter);
            assign_expr_site_ids_expr(then_expr, counter);
            assign_expr_site_ids_expr(else_expr, counter);
        }
        Expr::SuperQualifier(qualifier, _) => assign_expr_site_ids_expr(qualifier, counter),
        _ => {}
    }
}

fn assign_expr_site_ids_stmt(stmt: &mut Stmt, counter: &mut u32) {
    match stmt {
        Stmt::Block(block) => assign_expr_site_ids_block(block, counter),
        Stmt::LocalVar { declarations, .. } => {
            for declaration in declarations {
                if let Some(init) = declaration.init.as_mut() {
                    assign_expr_site_ids_expr(init, counter);
                }
            }
        }
        Stmt::Expr { expr, .. } => assign_expr_site_ids_expr(expr, counter),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                assign_expr_site_ids_expr(value, counter);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            assign_expr_site_ids_expr(cond, counter);
            assign_expr_site_ids_stmt(then_branch, counter);
            if let Some(else_branch) = else_branch {
                assign_expr_site_ids_stmt(else_branch, counter);
            }
        }
        Stmt::While { cond, body, .. } => {
            assign_expr_site_ids_expr(cond, counter);
            assign_expr_site_ids_stmt(body, counter);
        }
        Stmt::DoWhile { body, cond, .. } => {
            assign_expr_site_ids_stmt(body, counter);
            assign_expr_site_ids_expr(cond, counter);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for statement in init {
                assign_expr_site_ids_stmt(statement, counter);
            }
            if let Some(cond) = cond {
                assign_expr_site_ids_expr(cond, counter);
            }
            for expr in update {
                assign_expr_site_ids_expr(expr, counter);
            }
            assign_expr_site_ids_stmt(body, counter);
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            assign_expr_site_ids_expr(iterable, counter);
            assign_expr_site_ids_stmt(body, counter);
        }
        Stmt::Throw { value, .. } => assign_expr_site_ids_expr(value, counter),
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(init) = resource.init.as_mut() {
                    assign_expr_site_ids_expr(init, counter);
                }
            }
            assign_expr_site_ids_block(body, counter);
            for catch in catches {
                assign_expr_site_ids_block(&mut catch.body, counter);
            }
            if let Some(finally) = finally {
                assign_expr_site_ids_block(finally, counter);
            }
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            assign_expr_site_ids_expr(selector, counter);
            for case in cases {
                for label in case.labels.iter_mut().flatten() {
                    assign_expr_site_ids_expr(label, counter);
                }
                for statement in &mut case.statements {
                    assign_expr_site_ids_stmt(statement, counter);
                }
            }
        }
        Stmt::Assert { cond, message, .. } => {
            assign_expr_site_ids_expr(cond, counter);
            if let Some(message) = message {
                assign_expr_site_ids_expr(message, counter);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
    }
}

fn assign_expr_site_ids_block(block: &mut Block, counter: &mut u32) {
    for statement in &mut block.statements {
        assign_expr_site_ids_stmt(statement, counter);
    }
}

fn assign_expr_site_ids(classes: &mut [ClassDecl]) {
    let mut counter = 1u32;
    for class in classes {
        for item in class
            .static_init
            .iter_mut()
            .chain(class.instance_init.iter_mut())
        {
            match item {
                InitItem::Field { expr, .. } => assign_expr_site_ids_expr(expr, &mut counter),
                InitItem::Block(block) => assign_expr_site_ids_block(block, &mut counter),
            }
        }
        for method in &mut class.methods {
            if let Some(body) = method.body.as_mut() {
                assign_expr_site_ids_block(body, &mut counter);
            }
        }
        for constant in &mut class.enum_constants {
            for arg in &mut constant.args {
                assign_expr_site_ids_expr(arg, &mut counter);
            }
        }
    }
}

fn collect_super_sites_init(item: &InitItem, class: &str, out: &mut Vec<SuperAccessSite>) {
    match item {
        InitItem::Field { expr, .. } => collect_super_sites_expr(expr, class, out),
        InitItem::Block(block) => collect_super_sites_block(block, class, out),
    }
}

fn collect_super_sites_block(block: &Block, class: &str, out: &mut Vec<SuperAccessSite>) {
    for statement in &block.statements {
        collect_super_sites_stmt(statement, class, out);
    }
}

fn collect_super_sites_stmt(statement: &Stmt, class: &str, out: &mut Vec<SuperAccessSite>) {
    match statement {
        Stmt::Block(block) => collect_super_sites_block(block, class, out),
        Stmt::LocalVar { declarations, .. } => {
            for declaration in declarations {
                if let Some(init) = &declaration.init {
                    collect_super_sites_expr(init, class, out);
                }
            }
        }
        Stmt::Expr { expr, .. } => collect_super_sites_expr(expr, class, out),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                collect_super_sites_expr(value, class, out);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            collect_super_sites_expr(cond, class, out);
            collect_super_sites_stmt(then_branch, class, out);
            if let Some(branch) = else_branch {
                collect_super_sites_stmt(branch, class, out);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_super_sites_expr(cond, class, out);
            collect_super_sites_stmt(body, class, out);
        }
        Stmt::DoWhile { body, cond, .. } => {
            collect_super_sites_stmt(body, class, out);
            collect_super_sites_expr(cond, class, out);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for statement in init {
                collect_super_sites_stmt(statement, class, out);
            }
            if let Some(cond) = cond {
                collect_super_sites_expr(cond, class, out);
            }
            for expr in update {
                collect_super_sites_expr(expr, class, out);
            }
            collect_super_sites_stmt(body, class, out);
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            collect_super_sites_expr(iterable, class, out);
            collect_super_sites_stmt(body, class, out);
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            collect_super_sites_expr(selector, class, out);
            for case in cases {
                for label in case.labels.iter().flatten() {
                    collect_super_sites_expr(label, class, out);
                }
                for statement in &case.statements {
                    collect_super_sites_stmt(statement, class, out);
                }
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(init) = &resource.init {
                    collect_super_sites_expr(init, class, out);
                }
            }
            collect_super_sites_block(body, class, out);
            for catch in catches {
                collect_super_sites_block(&catch.body, class, out);
            }
            if let Some(finally) = finally {
                collect_super_sites_block(finally, class, out);
            }
        }
        Stmt::Throw { value, .. } => collect_super_sites_expr(value, class, out),
        Stmt::Assert { cond, message, .. } => {
            collect_super_sites_expr(cond, class, out);
            if let Some(message) = message {
                collect_super_sites_expr(message, class, out);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
    }
}

fn collect_super_sites_expr(expr: &Expr, class: &str, out: &mut Vec<SuperAccessSite>) {
    match expr {
        Expr::Assign { op, lhs, rhs, .. } => {
            if let Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } = lhs.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                let kind = match op {
                    AssignOp::Assign => SuperSiteKind::FieldSet,
                    _ => SuperSiteKind::FieldBinary(*op),
                };
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind,
                    site_id: *site_id,
                });
                collect_super_sites_expr(rhs, class, out);
                return;
            }
            collect_super_sites_expr(lhs, class, out);
            collect_super_sites_expr(rhs, class, out);
        }
        Expr::Unary { op, expr, .. }
            if matches!(
                op,
                UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec
            ) =>
        {
            if let Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } = expr.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::FieldUnary { op: *op },
                    site_id: *site_id,
                });
                return;
            }
            collect_super_sites_expr(expr, class, out);
        }
        Expr::Field {
            receiver,
            name,
            site_id,
            ..
        } => {
            if let Expr::QualifiedSuper(target, _) = receiver.as_ref() {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::FieldGet,
                    site_id: *site_id,
                });
            } else {
                collect_super_sites_expr(receiver, class, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } = callee.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::MethodCall {
                        arg_count: args.len(),
                    },
                    site_id: *site_id,
                });
            } else {
                collect_super_sites_expr(callee, class, out);
            }
            for arg in args {
                collect_super_sites_expr(arg, class, out);
            }
        }
        Expr::New { receiver, args, .. } => {
            if let Some(receiver) = receiver {
                collect_super_sites_expr(receiver, class, out);
            }
            for arg in args {
                collect_super_sites_expr(arg, class, out);
            }
        }
        Expr::NewArray { dims, init, .. } => {
            for dim in dims.iter().flatten() {
                collect_super_sites_expr(dim, class, out);
            }
            if let Some(init) = init {
                for item in init {
                    collect_super_sites_expr(item, class, out);
                }
            }
        }
        Expr::ArrayAccess { array, index, .. } => {
            collect_super_sites_expr(array, class, out);
            collect_super_sites_expr(index, class, out);
        }
        Expr::ArrayInit { elements, .. } => {
            for element in elements {
                collect_super_sites_expr(element, class, out);
            }
        }
        Expr::Instanceof { value, .. } => collect_super_sites_expr(value, class, out),
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
            collect_super_sites_expr(expr, class, out);
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_super_sites_expr(lhs, class, out);
            collect_super_sites_expr(rhs, class, out);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            collect_super_sites_expr(cond, class, out);
            collect_super_sites_expr(then_expr, class, out);
            collect_super_sites_expr(else_expr, class, out);
        }
        _ => {}
    }
}

fn annotation_value_from_const(value: &ConstValue, ty: &JType) -> Option<AnnotationValue> {
    match (ty, value) {
        (JType::Boolean, ConstValue::Integer(v)) => Some(AnnotationValue::Bool(*v != 0)),
        (JType::Char, ConstValue::Integer(v)) => Some(AnnotationValue::Char(*v as u16)),
        (JType::Byte | JType::Short | JType::Int, ConstValue::Integer(v)) => {
            Some(AnnotationValue::Int(*v))
        }
        (JType::Long, ConstValue::Long(v)) => Some(AnnotationValue::Long(*v)),
        (JType::Float, ConstValue::Float(bits)) => Some(AnnotationValue::Float(*bits)),
        (JType::Double, ConstValue::Double(bits)) => Some(AnnotationValue::Double(*bits)),
        (JType::Object(name), ConstValue::String(value)) if name == "java/lang/String" => {
            Some(AnnotationValue::String(value.clone()))
        }
        _ => None,
    }
}

fn rewrite_annotation_value(
    value: &mut AnnotationValue,
    constants: &BTreeMap<(String, String), AnnotationValue>,
) {
    match value {
        AnnotationValue::Enum(owner, name) => {
            let internal = owner
                .strip_prefix('L')
                .and_then(|text| text.strip_suffix(';'))
                .unwrap_or(owner);
            if let Some(replacement) = constants.get(&(internal.to_string(), name.clone())) {
                *value = replacement.clone();
            }
        }
        AnnotationValue::Annotation(decl) => rewrite_annotation_decl(decl, constants),
        AnnotationValue::Array(items) => {
            for item in items {
                rewrite_annotation_value(item, constants);
            }
        }
        _ => {}
    }
}

fn rewrite_annotation_decl(
    decl: &mut AnnotationDecl,
    constants: &BTreeMap<(String, String), AnnotationValue>,
) {
    for (_, value) in &mut decl.values {
        rewrite_annotation_value(value, constants);
    }
}

fn resolve_annotation_constants(classes: &mut [ClassDecl]) {
    let mut constants: BTreeMap<(String, String), AnnotationValue> = BTreeMap::new();
    for class in classes.iter() {
        for field in &class.fields {
            if let Some(value) = &field.constant
                && let Some(annotation_value) = annotation_value_from_const(value, &field.ty)
            {
                constants.insert(
                    (class.internal_name.clone(), field.name.clone()),
                    annotation_value,
                );
            }
        }
    }
    if constants.is_empty() {
        return;
    }
    for class in classes {
        for decl in class
            .annotations
            .iter_mut()
            .chain(class.invisible_annotations.iter_mut())
        {
            rewrite_annotation_decl(decl, &constants);
        }
        for field in &mut class.fields {
            for decl in field
                .annotations
                .iter_mut()
                .chain(field.invisible_annotations.iter_mut())
            {
                rewrite_annotation_decl(decl, &constants);
            }
        }
        for method in &mut class.methods {
            for decl in method
                .annotations
                .iter_mut()
                .chain(method.invisible_annotations.iter_mut())
            {
                rewrite_annotation_decl(decl, &constants);
            }
            if let Some(value) = method.annotation_default.as_mut() {
                rewrite_annotation_value(value, &constants);
            }
            for param in &mut method.params {
                for decl in param
                    .annotations
                    .iter_mut()
                    .chain(param.invisible_annotations.iter_mut())
                {
                    rewrite_annotation_decl(decl, &constants);
                }
            }
        }
    }
}

fn propagate_constants(classes: &mut [ClassDecl]) {
    for class_index in 0..classes.len() {
        let mut field_index = 0usize;
        while field_index < classes[class_index].fields.len() {
            let field = &classes[class_index].fields[field_index];
            if field.flags & ACC_STATIC == 0
                || field.flags & ACC_FINAL == 0
                || field.constant.is_some()
            {
                field_index += 1;
                continue;
            }
            let name = field.name.clone();
            let ty = field.ty.clone();
            let init_expr = classes[class_index]
                .static_init
                .iter()
                .find_map(|item| match item {
                    InitItem::Field {
                        name: item_name,
                        expr,
                        ..
                    } if *item_name == name => Some(expr.clone()),
                    _ => None,
                });
            let value = init_expr.and_then(|expr| {
                let class = &classes[class_index];
                let value = eval_class_const_local(&expr, class, classes)?;
                coerce_field_const(value, &ty)
            });
            if let Some(value) = value {
                classes[class_index].fields[field_index].constant = Some(value);
                classes[class_index].static_init.retain(|item| {
                    !matches!(item, InitItem::Field { name: item_name, .. } if *item_name == name)
                });
            }
            field_index += 1;
        }
    }
}

fn class_inside_local(class: &ClassDecl, classes: &[ClassDecl]) -> bool {
    if class.is_local && class.enclosing_method.is_some() {
        return true;
    }
    let mut current = class.outer.clone();
    let mut guard = 0;
    while let Some(name) = current {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(outer) = classes.iter().find(|item| item.internal_name == name) else {
            break;
        };
        if outer.is_local && outer.enclosing_method.is_some() {
            return true;
        }
        current = outer.outer.clone();
    }
    false
}

fn is_const_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit(..)
        | Expr::LongLit(..)
        | Expr::FloatLit(..)
        | Expr::DoubleLit(..)
        | Expr::CharLit(..)
        | Expr::BoolLit(..)
        | Expr::StringLit(..) => true,
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => is_const_expr(expr),
        Expr::Binary { lhs, rhs, .. } => is_const_expr(lhs) && is_const_expr(rhs),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => is_const_expr(cond) && is_const_expr(then_expr) && is_const_expr(else_expr),
        _ => false,
    }
}

fn assign_captured_vars(classes: &mut [ClassDecl]) {
    let mut indices: Vec<usize> = classes
        .iter()
        .enumerate()
        .filter(|(_, class)| class_inside_local(class, classes))
        .map(|(index, _)| index)
        .collect();
    indices.sort_by_key(|&index| classes[index].internal_name.len());
    for index in indices {
        let consts = compute_class_constants(index, classes);
        classes[index].local_constants = consts;
        let caps = compute_class_captures(index, classes);
        if caps.is_empty() {
            continue;
        }
        classes[index].captured_vars = caps.clone();
        let outer_name = classes[index].outer_field.clone();
        for cap in &caps {
            let field = FieldDecl {
                name: cap.field.clone(),
                ty: cap.ty.clone(),
                flags: ACC_FINAL | ACC_SYNTHETIC,
                constant: None,
                constant_init: None,
                signature: None,
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
            };
            let position = outer_name
                .as_ref()
                .and_then(|name| classes[index].fields.iter().position(|f| &f.name == name));
            if let Some(position) = position {
                classes[index].fields.insert(position, field);
            } else {
                classes[index].fields.push(field);
            }
        }
        for method in classes[index]
            .methods
            .iter_mut()
            .filter(|method| method.is_constructor)
        {
            if method.signature.is_none() {
                let mut signature = String::from("(");
                for param in &method.params {
                    if param.synthetic && param.name.is_empty() {
                        continue;
                    }
                    signature.push_str(&param.ty.descriptor());
                }
                signature.push_str(")V");
                method.signature = Some(signature);
            }
            for cap in &caps {
                method.params.push(Param {
                    name: cap.source.clone(),
                    ty: cap.ty.clone(),
                    synthetic: true,
                    synthetic_flags: 0x1010,
                    param_flags: 0,
                    annotations: Vec::new(),
                    invisible_annotations: Vec::new(),
                });
            }
            let mut descriptor = String::from("(");
            for param in &method.params {
                descriptor.push_str(&param.ty.descriptor());
            }
            descriptor.push_str(")V");
            method.descriptor = descriptor;
            if method.synthetic_default {
                let class_line = classes[index].line;
                method.closing_line = class_line;
                if let Some(body) = method.body.as_mut() {
                    body.closing_line = class_line;
                }
            }
        }
    }
    let mut enclosing_updates: Vec<(usize, String)> = Vec::new();
    for class_index in 0..classes.len() {
        let Some((owner, name, desc)) = classes[class_index].enclosing_method.clone() else {
            continue;
        };
        let Some(owner_class) = classes.iter().find(|class| class.internal_name == owner) else {
            continue;
        };
        for method in &owner_class.methods {
            if method.name != name || !method.is_constructor {
                continue;
            }
            let caps_len = owner_class.captured_vars.len();
            let base_len = method.params.len().saturating_sub(caps_len);
            let mut source_desc = String::from("(");
            for param in &method.params[..base_len] {
                if param.synthetic && param.name.is_empty() {
                    continue;
                }
                source_desc.push_str(&param.ty.descriptor());
            }
            source_desc.push_str(")V");
            if source_desc == desc && method.descriptor != desc {
                enclosing_updates.push((class_index, method.descriptor.clone()));
                break;
            }
        }
    }
    for (class_index, new_desc) in enclosing_updates {
        if let Some((_, _, desc)) = &mut classes[class_index].enclosing_method {
            *desc = new_desc;
        }
    }
}

fn find_enclosing_method<'a>(
    class: &'a ClassDecl,
    name: &str,
    descriptor: &str,
) -> Option<&'a MethodDecl> {
    if let Some(method) = class
        .methods
        .iter()
        .find(|method| method.name == name && method.descriptor == descriptor)
    {
        return Some(method);
    }
    let old_params = descriptor.split(')').next().unwrap_or(descriptor);
    class
        .methods
        .iter()
        .find(|method| method.name == name && method.descriptor.starts_with(old_params))
}

fn const_to_i64_local(value: &ConstValue) -> Option<i64> {
    match value {
        ConstValue::Integer(value) => Some(i64::from(*value)),
        ConstValue::Long(value) => Some(*value),
        _ => None,
    }
}

fn const_to_f64_local(value: &ConstValue) -> Option<f64> {
    match value {
        ConstValue::Integer(value) => Some(f64::from(*value)),
        ConstValue::Long(value) => Some(*value as f64),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits) as f64),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits)),
        _ => None,
    }
}

fn const_display_local(value: &ConstValue, ty: &JType) -> Option<String> {
    match value {
        ConstValue::String(value) => Some(value.clone()),
        ConstValue::Integer(value) => match ty {
            JType::Boolean => Some(if *value == 0 { "false" } else { "true" }.into()),
            JType::Char => Some(char::from_u32(*value as u32)?.to_string()),
            JType::Int | JType::Byte | JType::Short => Some((*value).to_string()),
            _ => Some(value.to_string()),
        },
        ConstValue::Long(value) => Some(value.to_string()),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits).to_string()),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits).to_string()),
    }
}

fn eval_local_const(expr: &Expr) -> Option<ConstValue> {
    match expr {
        Expr::IntLit(value, _) => Some(ConstValue::Integer(*value)),
        Expr::LongLit(value, _) => Some(ConstValue::Long(*value)),
        Expr::FloatLit(bits, _) => Some(ConstValue::Float(*bits)),
        Expr::DoubleLit(bits, _) => Some(ConstValue::Double(*bits)),
        Expr::CharLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::BoolLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::StringLit(value, _) => Some(ConstValue::String(value.clone())),
        Expr::Unary { op, expr, .. } => match op {
            crate::model::UnaryOp::Plus => eval_local_const(expr),
            crate::model::UnaryOp::Minus => match eval_local_const(expr)? {
                ConstValue::Integer(v) => Some(ConstValue::Integer(v.wrapping_neg())),
                ConstValue::Long(v) => Some(ConstValue::Long(v.wrapping_neg())),
                ConstValue::Float(bits) => {
                    Some(ConstValue::Float((-f32::from_bits(bits)).to_bits()))
                }
                ConstValue::Double(bits) => {
                    Some(ConstValue::Double((-f64::from_bits(bits)).to_bits()))
                }
                other => Some(other),
            },
            crate::model::UnaryOp::BitNot => match eval_local_const(expr)? {
                ConstValue::Integer(v) => Some(ConstValue::Integer(!v)),
                ConstValue::Long(v) => Some(ConstValue::Long(!v)),
                _ => None,
            },
            crate::model::UnaryOp::Not => match eval_local_const(expr)? {
                ConstValue::Integer(v) => Some(ConstValue::Integer(i32::from(v == 0))),
                ConstValue::Long(v) => Some(ConstValue::Integer(i32::from(v == 0))),
                _ => None,
            },
            _ => None,
        },
        Expr::Binary { op, lhs, rhs, .. } => {
            if matches!(op, crate::model::BinOp::Add)
                && (matches!(eval_local_const(lhs), Some(ConstValue::String(_)))
                    || matches!(eval_local_const(rhs), Some(ConstValue::String(_))))
            {
                let left = eval_local_const(lhs)?;
                let right = eval_local_const(rhs)?;
                let ls = match left {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(lhs))?,
                };
                let rs = match right {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(rhs))?,
                };
                return Some(ConstValue::String(format!("{ls}{rs}")));
            }
            let left = eval_local_const(lhs)?;
            let right = eval_local_const(rhs)?;
            if let (Some(l), Some(r)) = (const_to_i64_local(&left), const_to_i64_local(&right)) {
                let l = l as i32;
                let r = r as i32;
                let is_long =
                    matches!(left, ConstValue::Long(_)) || matches!(right, ConstValue::Long(_));
                let value = match op {
                    crate::model::BinOp::Add => l.wrapping_add(r),
                    crate::model::BinOp::Sub => l.wrapping_sub(r),
                    crate::model::BinOp::Mul => l.wrapping_mul(r),
                    crate::model::BinOp::Div if r != 0 => l.wrapping_div(r),
                    crate::model::BinOp::Rem if r != 0 => l.wrapping_rem(r),
                    crate::model::BinOp::And => l & r,
                    crate::model::BinOp::Or => l | r,
                    crate::model::BinOp::Xor => l ^ r,
                    crate::model::BinOp::Shl => l.wrapping_shl(r as u32),
                    crate::model::BinOp::Shr => l.wrapping_shr(r as u32),
                    crate::model::BinOp::Ushr => ((l as u32).wrapping_shr(r as u32)) as i32,
                    crate::model::BinOp::Eq => i32::from(l == r),
                    crate::model::BinOp::Ne => i32::from(l != r),
                    crate::model::BinOp::Lt => i32::from(l < r),
                    crate::model::BinOp::Le => i32::from(l <= r),
                    crate::model::BinOp::Gt => i32::from(l > r),
                    crate::model::BinOp::Ge => i32::from(l >= r),
                    _ => return None,
                };
                if is_long
                    && !matches!(
                        op,
                        crate::model::BinOp::Eq
                            | crate::model::BinOp::Ne
                            | crate::model::BinOp::Lt
                            | crate::model::BinOp::Le
                            | crate::model::BinOp::Gt
                            | crate::model::BinOp::Ge
                    )
                {
                    return Some(ConstValue::Long(i64::from(value)));
                }
                return Some(ConstValue::Integer(value));
            }
            let l = const_to_f64_local(&left)?;
            let r = const_to_f64_local(&right)?;
            let value = match op {
                crate::model::BinOp::Add => l + r,
                crate::model::BinOp::Sub => l - r,
                crate::model::BinOp::Mul => l * r,
                crate::model::BinOp::Div => l / r,
                crate::model::BinOp::Rem => l % r,
                _ => return None,
            };
            if matches!(left, ConstValue::Double(_)) || matches!(right, ConstValue::Double(_)) {
                Some(ConstValue::Double(value.to_bits()))
            } else {
                Some(ConstValue::Float((value as f32).to_bits()))
            }
        }
        Expr::Cast { expr, .. } => eval_local_const(expr),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            let cond = eval_local_const(cond)?;
            if const_to_i64_local(&cond)? != 0 {
                eval_local_const(then_expr)
            } else {
                eval_local_const(else_expr)
            }
        }
        _ => None,
    }
}

fn collect_stmt_const_decls_block(block: &Block, out: &mut BTreeMap<String, (JType, ConstValue)>) {
    for statement in &block.statements {
        collect_stmt_const_decls(statement, out);
    }
}

fn collect_stmt_const_decls(statement: &Stmt, out: &mut BTreeMap<String, (JType, ConstValue)>) {
    match statement {
        Stmt::Block(block) => collect_stmt_const_decls_block(block, out),
        Stmt::LocalVar {
            ty,
            declarations,
            flags,
            ..
        } => {
            if flags & ACC_FINAL != 0 {
                for declaration in declarations {
                    if let Some(init) = &declaration.init
                        && let Some(value) = eval_local_const(init)
                    {
                        let mut declared_ty = ty.clone();
                        for _ in 0..declaration.dims {
                            declared_ty = JType::Array(alloc::boxed::Box::new(declared_ty));
                        }
                        if matches!(&declared_ty, JType::Object(name) if name == "var") {
                            declared_ty = simple_local_type(init);
                        }
                        out.entry(declaration.name.clone())
                            .or_insert((declared_ty, value));
                    }
                }
            }
        }
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_stmt_const_decls(then_branch, out);
            if let Some(else_branch) = else_branch {
                collect_stmt_const_decls(else_branch, out);
            }
        }
        Stmt::While { body, .. } | Stmt::DoWhile { body, .. } => {
            collect_stmt_const_decls(body, out);
        }
        Stmt::For { init, body, .. } => {
            for statement in init {
                collect_stmt_const_decls(statement, out);
            }
            collect_stmt_const_decls(body, out);
        }
        Stmt::EnhancedFor { body, .. } => collect_stmt_const_decls(body, out),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            collect_stmt_const_decls_block(body, out);
            for catch in catches {
                collect_stmt_const_decls_block(&catch.body, out);
            }
            if let Some(finally) = finally {
                collect_stmt_const_decls_block(finally, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for case in cases {
                for statement in &case.statements {
                    collect_stmt_const_decls(statement, out);
                }
            }
        }
        _ => {}
    }
}

fn compute_class_constants(
    index: usize,
    classes: &[ClassDecl],
) -> BTreeMap<String, (JType, ConstValue)> {
    let class = &classes[index];
    let mut result = BTreeMap::new();
    let mut start_owner = None;
    let mut start_name = None;
    let mut start_desc = None;
    if class.is_local {
        if let Some((owner, name, desc)) = &class.enclosing_method {
            start_owner = Some(owner.clone());
            start_name = Some(name.clone());
            start_desc = Some(desc.clone());
        }
    }
    if start_owner.is_none() {
        let mut current = class.outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let Some(outer) = classes.iter().find(|item| item.internal_name == name) else {
                break;
            };
            if outer.is_local {
                if let Some((owner, method_name, method_desc)) = &outer.enclosing_method {
                    start_owner = Some(owner.clone());
                    start_name = Some(method_name.clone());
                    start_desc = Some(method_desc.clone());
                }
                break;
            }
            current = outer.outer.clone();
        }
    }
    let (Some(mut current_owner), Some(mut current_name), Some(mut current_desc)) =
        (start_owner, start_name, start_desc)
    else {
        return result;
    };
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(owner) = classes
            .iter()
            .find(|class| class.internal_name == current_owner)
        else {
            break;
        };
        if let Some(method) = find_enclosing_method(owner, &current_name, &current_desc) {
            if let Some(body) = &method.body {
                let mut found = BTreeMap::new();
                collect_stmt_const_decls_block(body, &mut found);
                for (name, value) in found {
                    result.entry(name).or_insert(value);
                }
            }
        }
        if owner.is_local {
            if let Some((next_owner, next_name, next_desc)) = &owner.enclosing_method {
                current_owner = next_owner.clone();
                current_name = next_name.clone();
                current_desc = next_desc.clone();
                continue;
            }
        }
        break;
    }
    result
}

#[derive(Clone, Debug)]
struct FreeVarSym {
    origin: String,
    name: String,
    ty: JType,
}

#[derive(Clone, Debug)]
struct VarBinding {
    origin: String,
    name: String,
    ty: JType,
    is_const: bool,
    inside_root: bool,
    rank: u8,
}

#[derive(Default)]
struct CaptureMemo {
    memo: BTreeMap<String, Vec<FreeVarSym>>,
    visiting: BTreeSet<String>,
}

#[derive(Clone, Default)]
struct ScanEnv {
    scopes: Vec<Vec<VarBinding>>, // outermost first
}

impl ScanEnv {
    fn push_scope(&mut self, scope: Vec<VarBinding>) {
        self.scopes.push(scope);
    }

    fn resolve(&self, name: &str) -> Option<VarBinding> {
        for scope in self.scopes.iter().rev() {
            for binding in scope.iter().rev() {
                if binding.name == name {
                    return Some(binding.clone());
                }
            }
        }
        None
    }
}

fn method_source_descriptor(method: &MethodDecl) -> String {
    let mut desc = String::from("(");
    for param in &method.params {
        if param.synthetic {
            continue;
        }
        desc.push_str(&param.ty.descriptor());
    }
    desc.push(')');
    desc.push_str(&method.return_ty.descriptor());
    desc
}

fn method_matches_enclosing(method: &MethodDecl, desc: &str) -> bool {
    method.descriptor == desc || method_source_descriptor(method) == desc
}

fn method_key(method: &MethodDecl) -> String {
    alloc::format!(
        "{}@{}:{}",
        method.name,
        method.line,
        method_source_descriptor(method)
    )
}

fn collect_local_binding_infos_block(block: &Block, out: &mut Vec<(String, JType, bool)>) {
    for statement in &block.statements {
        collect_local_binding_infos_stmt(statement, out);
    }
}

fn collect_local_binding_infos_stmt(statement: &Stmt, out: &mut Vec<(String, JType, bool)>) {
    match statement {
        Stmt::Block(block) => collect_local_binding_infos_block(block, out),
        Stmt::LocalVar {
            ty,
            declarations,
            flags,
            ..
        } => {
            for declaration in declarations {
                let mut declared_ty = ty.clone();
                for _ in 0..declaration.dims {
                    declared_ty = JType::Array(alloc::boxed::Box::new(declared_ty));
                }
                if matches!(&declared_ty, JType::Object(name) if name == "var")
                    && let Some(init) = &declaration.init
                {
                    declared_ty = simple_local_type(init);
                }
                let is_const =
                    flags & ACC_FINAL != 0 && declaration.init.as_ref().is_some_and(is_const_expr);
                out.push((declaration.name.clone(), declared_ty, is_const));
            }
        }
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_local_binding_infos_stmt(then_branch, out);
            if let Some(else_branch) = else_branch {
                collect_local_binding_infos_stmt(else_branch, out);
            }
        }
        Stmt::While { body, .. } | Stmt::DoWhile { body, .. } => {
            collect_local_binding_infos_stmt(body, out);
        }
        Stmt::For { init, body, .. } => {
            for stmt in init {
                collect_local_binding_infos_stmt(stmt, out);
            }
            collect_local_binding_infos_stmt(body, out);
        }
        Stmt::EnhancedFor {
            var_name,
            var_ty,
            body,
            ..
        } => {
            let ty = if matches!(var_ty, JType::Object(name) if name == "var") {
                JType::Object("java/lang/Object".into())
            } else {
                var_ty.clone()
            };
            out.push((var_name.clone(), ty, false));
            collect_local_binding_infos_stmt(body, out);
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(name) = &resource.name {
                    let ty = resource.ty.clone().unwrap_or_else(|| {
                        resource
                            .init
                            .as_ref()
                            .map(simple_local_type)
                            .unwrap_or_else(|| JType::Object("java/lang/Object".into()))
                    });
                    out.push((name.clone(), ty, false));
                }
            }
            collect_local_binding_infos_block(body, out);
            for catch in catches {
                out.push((catch.name.clone(), catch.ty.clone(), false));
                collect_local_binding_infos_block(&catch.body, out);
            }
            if let Some(finally) = finally {
                collect_local_binding_infos_block(finally, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for case in cases {
                for statement in &case.statements {
                    collect_local_binding_infos_stmt(statement, out);
                }
            }
        }
        _ => {}
    }
}

fn method_scope_bindings(class_internal: &str, method: &MethodDecl) -> Vec<VarBinding> {
    let mut result = Vec::new();
    let key = method_key(method);
    let mut param_index = 0usize;
    for param in &method.params {
        if param.synthetic {
            continue;
        }
        if param.name.is_empty() {
            param_index += 1;
            continue;
        }
        result.push(VarBinding {
            origin: alloc::format!("{class_internal}#{key}#p{param_index}"),
            name: param.name.clone(),
            ty: param.ty.clone(),
            is_const: false,
            inside_root: true,
            rank: 0,
        });
        param_index += 1;
    }
    if let Some(body) = &method.body {
        let mut locals = Vec::new();
        collect_local_binding_infos_block(body, &mut locals);
        for (index, (name, ty, is_const)) in locals.into_iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            result.push(VarBinding {
                origin: alloc::format!("{class_internal}#{key}#l{index}"),
                name,
                ty,
                is_const,
                inside_root: true,
                rank: 0,
            });
        }
    }
    result
}

fn enclosing_method_chain(index: usize, classes: &[ClassDecl]) -> Vec<(usize, usize)> {
    let mut pending: Option<(String, String, String)> = None;
    let class = &classes[index];
    if let Some(em) = &class.enclosing_method {
        pending = Some(em.clone());
    } else {
        let mut current = class.outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let Some(outer) = classes.iter().find(|item| item.internal_name == name) else {
                break;
            };
            if let Some(em) = &outer.enclosing_method {
                pending = Some(em.clone());
                break;
            }
            current = outer.outer.clone();
        }
    }
    let mut result = Vec::new();
    let mut guard = 0;
    while let Some((owner, method_name, method_desc)) = pending {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(owner_index) = classes.iter().position(|item| item.internal_name == owner) else {
            break;
        };
        let owner_class = &classes[owner_index];
        let Some(method_index) = owner_class.methods.iter().position(|method| {
            method.name == method_name && method_matches_enclosing(method, &method_desc)
        }) else {
            break;
        };
        result.push((owner_index, method_index));
        pending = if let Some(em) = &owner_class.enclosing_method {
            Some(em.clone())
        } else {
            let mut next = None;
            let mut current = owner_class.outer.clone();
            let mut inner_guard = 0;
            while let Some(name) = current {
                inner_guard += 1;
                if inner_guard > 32 {
                    break;
                }
                let Some(outer) = classes.iter().find(|item| item.internal_name == name) else {
                    break;
                };
                if let Some(em) = &outer.enclosing_method {
                    next = Some(em.clone());
                    break;
                }
                current = outer.outer.clone();
            }
            next
        };
    }
    result
}

fn build_outer_scopes(class: &ClassDecl, classes: &[ClassDecl]) -> Vec<Vec<VarBinding>> {
    let Some(index) = classes
        .iter()
        .position(|item| item.internal_name == class.internal_name)
    else {
        return Vec::new();
    };
    let chain = enclosing_method_chain(index, classes);
    let mut inner_first: Vec<Vec<VarBinding>> = Vec::new();
    for (rank, (owner_index, method_index)) in chain.iter().enumerate() {
        let owner = &classes[*owner_index];
        let method = &owner.methods[*method_index];
        let mut bindings = method_scope_bindings(&owner.internal_name, method);
        for binding in &mut bindings {
            binding.inside_root = false;
            binding.rank = rank.min(254) as u8;
        }
        inner_first.push(bindings);
    }
    inner_first.reverse();
    inner_first
}

fn class_has_source_field_in_hierarchy(
    start: &str,
    name: &str,
    classes: &[ClassDecl],
    visited: &mut BTreeSet<String>,
) -> bool {
    if !visited.insert(start.to_string()) {
        return false;
    }
    let Some(class) = classes.iter().find(|item| item.internal_name == start) else {
        return false;
    };
    if class
        .fields
        .iter()
        .any(|field| field.name == name && field.flags & ACC_SYNTHETIC == 0)
    {
        return true;
    }
    if !class.super_name.is_empty()
        && class.super_name != "java/lang/Object"
        && class_has_source_field_in_hierarchy(&class.super_name, name, classes, visited)
    {
        return true;
    }
    for interface in &class.interfaces {
        if class_has_source_field_in_hierarchy(interface, name, classes, visited) {
            return true;
        }
    }
    false
}

fn field_shadows_name(field_chain: &[String], name: &str, classes: &[ClassDecl]) -> bool {
    for class_name in field_chain {
        let mut visited = BTreeSet::new();
        if class_has_source_field_in_hierarchy(class_name, name, classes, &mut visited) {
            return true;
        }
    }
    false
}

fn class_field_chain(index: usize, classes: &[ClassDecl]) -> Vec<String> {
    let mut chain = Vec::new();
    let mut current = Some(classes[index].internal_name.clone());
    let mut guard = 0;
    while let Some(name) = current {
        guard += 1;
        if guard > 32 {
            break;
        }
        chain.push(name.clone());
        current = classes
            .iter()
            .find(|class| class.internal_name == name)
            .and_then(|class| class.outer.clone());
    }
    chain
}

struct FreeVarScanner<'a, 'm> {
    classes: &'a [ClassDecl],
    memo: &'m mut CaptureMemo,
    vars: Vec<FreeVarSym>,
    seen: BTreeSet<String>,
}

impl<'a, 'm> FreeVarScanner<'a, 'm> {
    fn add_free_sym(&mut self, sym: FreeVarSym) {
        if self.seen.insert(sym.origin.clone()) {
            self.vars.push(sym);
        }
    }

    fn add_class_freevars(&mut self, class_name: &str) {
        let Some(index) = self
            .classes
            .iter()
            .position(|class| class.internal_name == class_name)
        else {
            return;
        };
        if !class_inside_local(&self.classes[index], self.classes) {
            return;
        }
        let fvs = compute_class_freevars(index, self.classes, self.memo);
        for sym in fvs.into_iter().rev() {
            self.add_free_sym(sym);
        }
    }

    fn scan_class_body(&mut self, index: usize, base_env: &ScanEnv) {
        let class = &self.classes[index];
        let field_chain = class_field_chain(index, self.classes);
        for item in class.static_init.iter().chain(class.instance_init.iter()) {
            match item {
                InitItem::Field { expr, .. } => {
                    self.scan_expr(expr, base_env, &field_chain);
                }
                InitItem::Block(block) => {
                    self.scan_block(block, base_env, &field_chain, None);
                }
            }
        }
        for method in &class.methods {
            let mut env = base_env.clone();
            let bindings = method_scope_bindings(&class.internal_name, method);
            env.push_scope(bindings);
            let body = method.body.as_ref();
            let is_constructor = method.is_constructor;
            let super_class = class.super_name.clone();
            let has_explicit_call = body
                .is_some_and(|body| block_has_constructor_call(&body.statements, is_constructor));
            let has_this_call =
                body.is_some_and(|body| block_has_this_constructor_call(&body.statements));
            if is_constructor && !has_this_call && (method.synthetic_default || !has_explicit_call)
            {
                self.add_class_freevars(&super_class);
            }
            if let Some(body) = body {
                self.scan_block(
                    body,
                    &env,
                    &field_chain,
                    if is_constructor {
                        Some(super_class.as_str())
                    } else {
                        None
                    },
                );
            }
            // Local classes declared in this method see this method's locals.
            let child_indices: Vec<usize> = self
                .classes
                .iter()
                .enumerate()
                .filter(|(_, child)| {
                    child.outer.as_deref() == Some(class.internal_name.as_str())
                        && child.is_local
                        && child
                            .enclosing_method
                            .as_ref()
                            .is_some_and(|(owner, name, desc)| {
                                owner == &class.internal_name
                                    && method.name == *name
                                    && method_matches_enclosing(method, desc)
                            })
                })
                .map(|(idx, _)| idx)
                .collect();
            for child in child_indices {
                self.scan_class_body(child, &env);
            }
        }
        // Member classes of this class (but not local classes handled above).
        let member_children: Vec<usize> = self
            .classes
            .iter()
            .enumerate()
            .filter(|(_, child)| {
                child.outer.as_deref() == Some(class.internal_name.as_str())
                    && !child.is_local
                    && child.enclosing_method.is_none()
            })
            .map(|(idx, _)| idx)
            .collect();
        for child in member_children {
            self.scan_class_body(child, base_env);
        }
    }

    fn scan_block(
        &mut self,
        block: &Block,
        env: &ScanEnv,
        field_chain: &[String],
        constructor_super: Option<&str>,
    ) {
        self.scan_statements(&block.statements, env, field_chain, constructor_super);
    }

    fn scan_statements(
        &mut self,
        statements: &[Stmt],
        env: &ScanEnv,
        field_chain: &[String],
        constructor_super: Option<&str>,
    ) {
        for statement in statements {
            self.scan_stmt(statement, env, field_chain, constructor_super);
        }
    }

    fn scan_stmt(
        &mut self,
        statement: &Stmt,
        env: &ScanEnv,
        field_chain: &[String],
        constructor_super: Option<&str>,
    ) {
        match statement {
            Stmt::Block(block) => self.scan_block(block, env, field_chain, constructor_super),
            Stmt::LocalVar { declarations, .. } => {
                for declaration in declarations {
                    if let Some(init) = &declaration.init {
                        self.scan_expr(init, env, field_chain);
                    }
                }
            }
            Stmt::Expr { expr, .. } => {
                if let Some(super_name) = constructor_super
                    && let Expr::Call { callee, args, .. } = expr
                    && matches!(callee.as_ref(), Expr::Super(_) | Expr::SuperQualifier(..))
                {
                    self.add_class_freevars(super_name);
                    if let Expr::SuperQualifier(qualifier, _) = callee.as_ref() {
                        self.scan_expr(qualifier, env, field_chain);
                    }
                    for arg in args {
                        self.scan_expr(arg, env, field_chain);
                    }
                    return;
                }
                self.scan_expr(expr, env, field_chain);
            }
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.scan_expr(value, env, field_chain);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_expr(cond, env, field_chain);
                self.scan_stmt(then_branch, env, field_chain, constructor_super);
                if let Some(else_branch) = else_branch {
                    self.scan_stmt(else_branch, env, field_chain, constructor_super);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.scan_expr(cond, env, field_chain);
                self.scan_stmt(body, env, field_chain, constructor_super);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.scan_stmt(body, env, field_chain, constructor_super);
                self.scan_expr(cond, env, field_chain);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.scan_statements(init, env, field_chain, constructor_super);
                if let Some(cond) = cond {
                    self.scan_expr(cond, env, field_chain);
                }
                for expr in update {
                    self.scan_expr(expr, env, field_chain);
                }
                self.scan_stmt(body, env, field_chain, constructor_super);
            }
            Stmt::EnhancedFor { iterable, body, .. } => {
                self.scan_expr(iterable, env, field_chain);
                self.scan_stmt(body, env, field_chain, constructor_super);
            }
            Stmt::Throw { value, .. } => self.scan_expr(value, env, field_chain),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                ..
            } => {
                for resource in resources {
                    if let Some(init) = &resource.init {
                        self.scan_expr(init, env, field_chain);
                    }
                }
                self.scan_block(body, env, field_chain, constructor_super);
                for catch in catches {
                    self.scan_block(&catch.body, env, field_chain, constructor_super);
                }
                if let Some(finally) = finally {
                    self.scan_block(finally, env, field_chain, constructor_super);
                }
            }
            Stmt::Switch {
                selector, cases, ..
            } => {
                self.scan_expr(selector, env, field_chain);
                for case in cases {
                    for label in case.labels.iter().flatten() {
                        self.scan_expr(label, env, field_chain);
                    }
                    self.scan_statements(&case.statements, env, field_chain, constructor_super);
                }
            }
            Stmt::Assert { cond, message, .. } => {
                self.scan_expr(cond, env, field_chain);
                if let Some(message) = message {
                    self.scan_expr(message, env, field_chain);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
        }
    }

    fn scan_expr(&mut self, expr: &Expr, env: &ScanEnv, field_chain: &[String]) {
        match expr {
            Expr::Name(name, _) => {
                if let Some(binding) = env.resolve(name) {
                    if !binding.inside_root
                        && !binding.is_const
                        && !field_shadows_name(field_chain, name, self.classes)
                    {
                        self.add_free_sym(FreeVarSym {
                            origin: binding.origin,
                            name: binding.name,
                            ty: binding.ty,
                        });
                    }
                }
            }
            Expr::Field { receiver, .. } => self.scan_expr(receiver, env, field_chain),
            Expr::Call { callee, args, .. } => {
                match callee.as_ref() {
                    Expr::Name(..) => {}
                    other => self.scan_expr(other, env, field_chain),
                }
                for arg in args {
                    self.scan_expr(arg, env, field_chain);
                }
            }
            Expr::New {
                receiver,
                type_name,
                args,
                ..
            } => {
                self.add_class_freevars(type_name);
                if let Some(receiver) = receiver {
                    self.scan_expr(receiver, env, field_chain);
                }
                for arg in args {
                    self.scan_expr(arg, env, field_chain);
                }
            }
            Expr::NewArray { dims, init, .. } => {
                for dim in dims.iter().flatten() {
                    self.scan_expr(dim, env, field_chain);
                }
                if let Some(init) = init {
                    for item in init {
                        self.scan_expr(item, env, field_chain);
                    }
                }
            }
            Expr::ArrayAccess { array, index, .. } => {
                self.scan_expr(array, env, field_chain);
                self.scan_expr(index, env, field_chain);
            }
            Expr::ArrayInit { elements, .. } => {
                for element in elements {
                    self.scan_expr(element, env, field_chain);
                }
            }
            Expr::Instanceof { value, .. } => self.scan_expr(value, env, field_chain),
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.scan_expr(expr, env, field_chain)
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_expr(lhs, env, field_chain);
                self.scan_expr(rhs, env, field_chain);
            }
            Expr::Assign { lhs, rhs, .. } => {
                self.scan_expr(lhs, env, field_chain);
                self.scan_expr(rhs, env, field_chain);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr(cond, env, field_chain);
                self.scan_expr(then_expr, env, field_chain);
                self.scan_expr(else_expr, env, field_chain);
            }
            Expr::SuperQualifier(qualifier, _) => self.scan_expr(qualifier, env, field_chain),
            _ => {}
        }
    }
}

fn block_has_constructor_call(statements: &[Stmt], is_constructor: bool) -> bool {
    if !is_constructor {
        return false;
    }
    statements.iter().any(|statement| {
        matches!(
            statement,
            Stmt::Expr {
                expr: Expr::Call { callee, .. },
                ..
            } if matches!(
                callee.as_ref(),
                Expr::Super(_) | Expr::This(_) | Expr::SuperQualifier(..)
            )
        )
    })
}

fn block_has_this_constructor_call(statements: &[Stmt]) -> bool {
    statements.iter().any(|statement| {
        matches!(
            statement,
            Stmt::Expr {
                expr: Expr::Call { callee, .. },
                ..
            } if matches!(callee.as_ref(), Expr::This(_))
        )
    })
}

fn compute_class_freevars(
    index: usize,
    classes: &[ClassDecl],
    memo: &mut CaptureMemo,
) -> Vec<FreeVarSym> {
    let class = &classes[index];
    if let Some(cached) = memo.memo.get(&class.internal_name) {
        return cached.clone();
    }
    if !memo.visiting.insert(class.internal_name.clone()) {
        return Vec::new();
    }
    let outer_scopes = build_outer_scopes(class, classes);
    let mut env = ScanEnv::default();
    for scope in outer_scopes {
        env.push_scope(scope);
    }
    let mut scanner = FreeVarScanner {
        classes,
        memo,
        vars: Vec::new(),
        seen: BTreeSet::new(),
    };
    scanner.scan_class_body(index, &env);
    let vars = scanner.vars;
    memo.visiting.remove(&class.internal_name);
    memo.memo.insert(class.internal_name.clone(), vars.clone());
    vars
}

fn compute_class_captures(index: usize, classes: &[ClassDecl]) -> Vec<CaptureVar> {
    let class = &classes[index];
    let mut memo = CaptureMemo::default();
    let fvs = compute_class_freevars(index, classes, &mut memo);
    if fvs.is_empty() {
        return Vec::new();
    }
    let outer_scopes = build_outer_scopes(class, classes);
    let mut origin_rank: BTreeMap<String, u8> = BTreeMap::new();
    for scope in outer_scopes {
        for binding in scope {
            origin_rank.entry(binding.origin).or_insert(binding.rank);
        }
    }
    let mut field_by_origin: BTreeMap<String, String> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for sym in fvs.iter().rev() {
        let count = counts.entry(sym.name.clone()).or_insert(0);
        let field = if *count == 0 {
            alloc::format!("val${}", sym.name)
        } else {
            alloc::format!("val${}${}", sym.name, *count)
        };
        *count += 1;
        field_by_origin.insert(sym.origin.clone(), field);
    }
    let mut result = Vec::new();
    for sym in fvs {
        let Some(field) = field_by_origin.get(&sym.origin).cloned() else {
            continue;
        };
        let distance = origin_rank.get(&sym.origin).copied().unwrap_or(255);
        result.push(CaptureVar {
            source: sym.name,
            field,
            ty: sym.ty,
            origin: sym.origin,
            distance,
        });
    }
    result
}

fn simple_local_type(expr: &Expr) -> JType {
    match expr {
        Expr::IntLit(..) => JType::Int,
        Expr::LongLit(..) => JType::Long,
        Expr::FloatLit(..) => JType::Float,
        Expr::DoubleLit(..) => JType::Double,
        Expr::CharLit(..) => JType::Char,
        Expr::BoolLit(..) => JType::Boolean,
        Expr::StringLit(..) => JType::Object("java/lang/String".into()),
        Expr::New { type_name, .. } => JType::Object(type_name.clone()),
        Expr::NullLit(..) => JType::Object("java/lang/Object".into()),
        _ => JType::Object("java/lang/Object".into()),
    }
}
