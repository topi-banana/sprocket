use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::model::{
    ACC_BRIDGE, ACC_ENUM, ACC_FINAL, ACC_INTERFACE, ACC_PRIVATE, ACC_STATIC, ACC_SUPER,
    ACC_SYNTHETIC, AccessorInfo, AccessorKind, AnnotationDecl, AnnotationValue, AssignOp, Block,
    BridgeInfo, CaptureVar, ClassDecl, ConstValue, EnumSwitchMapInfo, Expr, FieldDecl, InitItem,
    JType, MethodDecl, Param, Stmt, jtype_from_descriptor, jtypes_from_descriptor,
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
    pub qualified_super_accessors:
        BTreeMap<(String, String, String, String, u8), QualifiedSuperAccessor>,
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
        let needs: Vec<bool> = classes
            .iter()
            .map(|class| class.outer_field.is_some() && class_uses_outer(class, &classes))
            .collect();
        for (class, needs_field) in classes.iter_mut().zip(needs) {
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
    ) -> Option<(String, String, Vec<JType>, JType)> {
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
                        return Some((current.clone(), descriptor, params, return_ty));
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
        let mut accessor_map = BTreeMap::new();
        let mut anums: BTreeMap<(String, String, String, String, bool), usize> = BTreeMap::new();
        let mut next_anum = 0usize;
        let mut generated_methods: BTreeMap<(String, String), String> = BTreeMap::new();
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
            let (member_owner, member_name, member_desc, member_ty, kind, acode, extra_params) =
                match site.kind {
                    SuperSiteKind::FieldGet => {
                        let Some(field) = self.resolve_field(&lookup, &site.name).or_else(|| {
                            crate::jdk_lookup::find_field_in_hierarchy(&lookup, &site.name).map(
                                |sig| FieldInfo {
                                    owner: sig.owner.to_string(),
                                    name: sig.name.to_string(),
                                    ty: jtype_from_descriptor(sig.desc),
                                    flags: 0,
                                    constant: None,
                                },
                            )
                        }) else {
                            continue;
                        };
                        let acode = 1u8;
                        (
                            field.owner,
                            field.name,
                            field.ty.descriptor(),
                            field.ty,
                            AccessorKind::FieldGet,
                            acode,
                            Vec::new(),
                        )
                    }
                    SuperSiteKind::FieldSet => {
                        let Some(field) = self.resolve_field(&lookup, &site.name).or_else(|| {
                            crate::jdk_lookup::find_field_in_hierarchy(&lookup, &site.name).map(
                                |sig| FieldInfo {
                                    owner: sig.owner.to_string(),
                                    name: sig.name.to_string(),
                                    ty: jtype_from_descriptor(sig.desc),
                                    flags: 0,
                                    constant: None,
                                },
                            )
                        }) else {
                            continue;
                        };
                        let acode = 3u8;
                        let ty = field.ty.clone();
                        (
                            field.owner,
                            field.name,
                            field.ty.descriptor(),
                            field.ty,
                            AccessorKind::FieldAssign,
                            acode,
                            alloc::vec![ty],
                        )
                    }
                    SuperSiteKind::FieldBinary(op) => {
                        let Some(field) = self.resolve_field(&lookup, &site.name).or_else(|| {
                            crate::jdk_lookup::find_field_in_hierarchy(&lookup, &site.name).map(
                                |sig| FieldInfo {
                                    owner: sig.owner.to_string(),
                                    name: sig.name.to_string(),
                                    ty: jtype_from_descriptor(sig.desc),
                                    flags: 0,
                                    constant: None,
                                },
                            )
                        }) else {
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
                        (
                            field.owner,
                            field.name,
                            field.ty.descriptor(),
                            field.ty,
                            AccessorKind::FieldBinary(op),
                            acode,
                            alloc::vec![rhs_ty],
                        )
                    }
                    SuperSiteKind::MethodCall { arg_count } => {
                        let Some((owner, desc, params, return_ty)) =
                            self.accessor_method_info(&lookup, &site.name, arg_count)
                        else {
                            continue;
                        };
                        (
                            owner,
                            site.name.clone(),
                            desc,
                            return_ty,
                            AccessorKind::MethodCall,
                            1u8,
                            params,
                        )
                    }
                };
            let is_method = matches!(kind, AccessorKind::MethodCall);
            let anum_key = (
                target_internal.clone(),
                member_owner.clone(),
                member_name.clone(),
                member_desc.clone(),
                is_method,
            );
            let anum = match anums.get(&anum_key) {
                Some(&value) => value,
                None => {
                    let value = next_anum;
                    next_anum += 1;
                    anums.insert(anum_key, value);
                    value
                }
            };
            let accessor_name = format!("access${}{}{}", anum, acode / 10, acode % 10);
            let map_key = (
                target_internal.clone(),
                member_owner.clone(),
                member_name.clone(),
                member_desc.clone(),
                acode,
            );
            if accessor_map.contains_key(&map_key) {
                continue;
            }
            let mut params = alloc::vec![JType::Object(target_internal.clone())];
            params.extend(extra_params);

            let accessor = QualifiedSuperAccessor {
                acc_owner: target_internal.clone(),
                name: accessor_name.clone(),
                descriptor: make_method_desc(&params, &member_ty),
                params,
                return_ty: member_ty.clone(),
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
                    kind,
                }),
            };
            let key = (target_internal.clone(), accessor_name.clone());
            if generated_methods.insert(key, accessor_name).is_none() {
                additions.push((target_internal, method));
            }
            accessor_map.insert(map_key, accessor);
        }
        for (class_name, method) in additions {
            if let Some(&position) = self.index.get(&class_name) {
                self.classes[position].methods.push(method);
            }
        }
        self.qualified_super_accessors = accessor_map;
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
                if !method.is_constructor
                    && method.bridge.is_none()
                    && method.name == method_name
                    && (is_start_class || method.flags & ACC_PRIVATE == 0)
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
                method_compatible_inherited(interface_method, class_method, &self.classes)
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

fn class_uses_outer(class: &ClassDecl, classes: &[ClassDecl]) -> bool {
    if is_subtype(
        &JType::Object(class.internal_name.clone()),
        &JType::Object("java/io/Serializable".into()),
        classes,
    ) {
        return true;
    }
    let has_qualified_this = class
        .methods
        .iter()
        .filter(|method| !method.is_constructor)
        .filter_map(|method| method.body.as_ref())
        .any(|body| block_uses_qualified_this(body, &class.name))
        || class
            .static_init
            .iter()
            .chain(class.instance_init.iter())
            .any(|item| match item {
                InitItem::Field { expr, .. } => expr_uses_qualified_this(expr, &class.name),
                InitItem::Block(block) => block_uses_qualified_this(block, &class.name),
            });
    if has_qualified_this {
        return true;
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut current = class.outer.clone();
    let mut guard = 0;
    while let Some(outer_name) = current {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(outer) = classes.iter().find(|item| item.internal_name == outer_name) else {
            break;
        };
        for field in &outer.fields {
            if field.flags & ACC_STATIC == 0 {
                names.insert(field.name.clone());
            }
        }
        for method in &outer.methods {
            if !method.is_constructor && method.flags & ACC_STATIC == 0 {
                names.insert(method.name.clone());
            }
        }
        current = outer.outer.clone();
    }
    if names.is_empty() {
        return false;
    }
    for field in &class.fields {
        names.remove(&field.name);
    }
    for method in &class.methods {
        if !method.is_constructor {
            names.remove(&method.name);
        }
    }
    if names.is_empty() {
        return false;
    }
    let uses_expr = |expr: &Expr| expr_uses_names(expr, &names);
    for item in class.static_init.iter().chain(class.instance_init.iter()) {
        match item {
            InitItem::Field { expr, .. } if uses_expr(expr) => return true,
            InitItem::Block(block) if block_uses_names(block, &names) => return true,
            _ => {}
        }
    }
    class
        .methods
        .iter()
        .filter(|method| !method.is_constructor)
        .filter_map(|method| method.body.as_ref())
        .any(|body| block_uses_names(body, &names))
}

fn block_uses_qualified_this(block: &Block, class_name: &str) -> bool {
    block
        .statements
        .iter()
        .any(|stmt| stmt_uses_qualified_this(stmt, class_name))
}

fn stmt_uses_qualified_this(statement: &Stmt, class_name: &str) -> bool {
    match statement {
        Stmt::Block(block) => block_uses_qualified_this(block, class_name),
        Stmt::LocalVar { declarations, .. } => declarations
            .iter()
            .filter_map(|d| d.init.as_ref())
            .any(|e| expr_uses_qualified_this(e, class_name)),
        Stmt::Expr { expr, .. } => expr_uses_qualified_this(expr, class_name),
        Stmt::Return { value, .. } => value
            .as_ref()
            .is_some_and(|e| expr_uses_qualified_this(e, class_name)),
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            expr_uses_qualified_this(cond, class_name)
                || stmt_uses_qualified_this(then_branch, class_name)
                || else_branch
                    .as_ref()
                    .is_some_and(|b| stmt_uses_qualified_this(b, class_name))
        }
        Stmt::While { cond, body, .. } => {
            expr_uses_qualified_this(cond, class_name) || stmt_uses_qualified_this(body, class_name)
        }
        Stmt::DoWhile { body, cond, .. } => {
            stmt_uses_qualified_this(body, class_name) || expr_uses_qualified_this(cond, class_name)
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            init.iter().any(|s| stmt_uses_qualified_this(s, class_name))
                || cond
                    .as_ref()
                    .is_some_and(|e| expr_uses_qualified_this(e, class_name))
                || update
                    .iter()
                    .any(|e| expr_uses_qualified_this(e, class_name))
                || stmt_uses_qualified_this(body, class_name)
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            expr_uses_qualified_this(iterable, class_name)
                || stmt_uses_qualified_this(body, class_name)
        }
        Stmt::Throw { value, .. } => expr_uses_qualified_this(value, class_name),
        Stmt::Assert { cond, message, .. } => {
            expr_uses_qualified_this(cond, class_name)
                || message
                    .as_ref()
                    .is_some_and(|e| expr_uses_qualified_this(e, class_name))
        }
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            block_uses_qualified_this(body, class_name)
                || catches
                    .iter()
                    .any(|c| block_uses_qualified_this(&c.body, class_name))
                || finally
                    .as_ref()
                    .is_some_and(|b| block_uses_qualified_this(b, class_name))
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            expr_uses_qualified_this(selector, class_name)
                || cases.iter().any(|c| {
                    c.statements
                        .iter()
                        .any(|s| stmt_uses_qualified_this(s, class_name))
                })
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => false,
    }
}

fn expr_uses_qualified_this(expr: &Expr, class_name: &str) -> bool {
    match expr {
        Expr::QualifiedThis(name, _) => name != class_name,
        Expr::QualifiedSuper(name, _) => name != class_name,
        Expr::Field { receiver, .. } => expr_uses_qualified_this(receiver, class_name),
        Expr::Call { callee, args, .. } => {
            expr_uses_qualified_this(callee, class_name)
                || args.iter().any(|a| expr_uses_qualified_this(a, class_name))
        }
        Expr::New { receiver, args, .. } => {
            receiver
                .as_ref()
                .is_some_and(|r| expr_uses_qualified_this(r, class_name))
                || args.iter().any(|a| expr_uses_qualified_this(a, class_name))
        }
        Expr::NewArray { dims, init, .. } => {
            dims.iter()
                .flatten()
                .any(|e| expr_uses_qualified_this(e, class_name))
                || init.as_ref().is_some_and(|items| {
                    items
                        .iter()
                        .any(|e| expr_uses_qualified_this(e, class_name))
                })
        }
        Expr::ArrayAccess { array, index, .. } => {
            expr_uses_qualified_this(array, class_name)
                || expr_uses_qualified_this(index, class_name)
        }
        Expr::ArrayInit { elements, .. } => elements
            .iter()
            .any(|e| expr_uses_qualified_this(e, class_name)),
        Expr::Instanceof { value, .. } => expr_uses_qualified_this(value, class_name),
        Expr::Unary { expr, .. } => expr_uses_qualified_this(expr, class_name),
        Expr::Binary { lhs, rhs, .. } => {
            expr_uses_qualified_this(lhs, class_name) || expr_uses_qualified_this(rhs, class_name)
        }
        Expr::Assign { lhs, rhs, .. } => {
            expr_uses_qualified_this(lhs, class_name) || expr_uses_qualified_this(rhs, class_name)
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            expr_uses_qualified_this(cond, class_name)
                || expr_uses_qualified_this(then_expr, class_name)
                || expr_uses_qualified_this(else_expr, class_name)
        }
        Expr::Cast { expr, .. } => expr_uses_qualified_this(expr, class_name),
        _ => false,
    }
}

fn block_uses_names(block: &Block, names: &BTreeSet<String>) -> bool {
    block
        .statements
        .iter()
        .any(|statement| stmt_uses_names(statement, names))
}

fn stmt_uses_names(statement: &Stmt, names: &BTreeSet<String>) -> bool {
    match statement {
        Stmt::Block(block) => block_uses_names(block, names),
        Stmt::LocalVar { declarations, .. } => declarations
            .iter()
            .filter_map(|declaration| declaration.init.as_ref())
            .any(|expr| expr_uses_names(expr, names)),
        Stmt::Expr { expr, .. } => expr_uses_names(expr, names),
        Stmt::Return { value, .. } => value
            .as_ref()
            .is_some_and(|expr| expr_uses_names(expr, names)),
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            expr_uses_names(cond, names)
                || stmt_uses_names(then_branch, names)
                || else_branch
                    .as_ref()
                    .is_some_and(|branch| stmt_uses_names(branch, names))
        }
        Stmt::While { cond, body, .. } => {
            expr_uses_names(cond, names) || stmt_uses_names(body, names)
        }
        Stmt::DoWhile { body, cond, .. } => {
            stmt_uses_names(body, names) || expr_uses_names(cond, names)
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            init.iter().any(|stmt| stmt_uses_names(stmt, names))
                || cond
                    .as_ref()
                    .is_some_and(|expr| expr_uses_names(expr, names))
                || update.iter().any(|expr| expr_uses_names(expr, names))
                || stmt_uses_names(body, names)
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            expr_uses_names(iterable, names) || stmt_uses_names(body, names)
        }
        Stmt::Throw { value, .. } => expr_uses_names(value, names),
        Stmt::Assert { cond, message, .. } => {
            expr_uses_names(cond, names)
                || message
                    .as_ref()
                    .is_some_and(|expr| expr_uses_names(expr, names))
        }
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            block_uses_names(body, names)
                || catches
                    .iter()
                    .any(|clause| block_uses_names(&clause.body, names))
                || finally
                    .as_ref()
                    .is_some_and(|block| block_uses_names(block, names))
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            expr_uses_names(selector, names)
                || cases.iter().any(|case| {
                    case.labels
                        .iter()
                        .flatten()
                        .any(|label| expr_uses_names(label, names))
                        || case
                            .statements
                            .iter()
                            .any(|stmt| stmt_uses_names(stmt, names))
                })
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => false,
    }
}

fn expr_uses_names(expr: &Expr, names: &BTreeSet<String>) -> bool {
    match expr {
        Expr::Name(name, _) => names.contains(name),
        Expr::Field { receiver, .. } => expr_uses_names(receiver, names),
        Expr::Call { callee, args, .. } => {
            expr_uses_names(callee, names) || args.iter().any(|arg| expr_uses_names(arg, names))
        }
        Expr::New { receiver, args, .. } => {
            receiver
                .as_ref()
                .is_some_and(|receiver| expr_uses_names(receiver, names))
                || args.iter().any(|arg| expr_uses_names(arg, names))
        }
        Expr::NewArray { dims, init, .. } => {
            dims.iter()
                .flatten()
                .any(|expr| expr_uses_names(expr, names))
                || init
                    .as_ref()
                    .is_some_and(|items| items.iter().any(|item| expr_uses_names(item, names)))
        }
        Expr::ArrayAccess { array, index, .. } => {
            expr_uses_names(array, names) || expr_uses_names(index, names)
        }
        Expr::ArrayInit { elements, .. } => elements
            .iter()
            .any(|element| expr_uses_names(element, names)),
        Expr::Instanceof { value, .. } => expr_uses_names(value, names),
        Expr::Unary { expr, .. } => expr_uses_names(expr, names),
        Expr::Binary { lhs, rhs, .. } => expr_uses_names(lhs, names) || expr_uses_names(rhs, names),
        Expr::Assign { lhs, rhs, .. } => expr_uses_names(lhs, names) || expr_uses_names(rhs, names),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            expr_uses_names(cond, names)
                || expr_uses_names(then_expr, names)
                || expr_uses_names(else_expr, names)
        }
        Expr::Cast { expr, .. } => expr_uses_names(expr, names),
        _ => false,
    }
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
    let program_like_assign = |from: &JType, to: &JType| is_subtype(from, to, classes);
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
    let widening = best_return_candidate(
        candidates
            .iter()
            .copied()
            .filter(|method| {
                method
                    .params
                    .iter()
                    .zip(args)
                    .all(|(param, arg)| program_like_assign(arg, &param.ty))
            })
            .collect(),
        classes,
    );
    let varargs = if exact.is_none() && widening.is_none() {
        all.iter().copied().find(|method| {
            if method.flags & 0x0080 == 0 || method.params.is_empty() {
                return false;
            }
            let fixed = method.params.len() - 1;
            if args.len() < fixed {
                return false;
            }
            let Some(JType::Array(element)) = method.params.last().map(|param| &param.ty) else {
                return false;
            };
            if !method.params[..fixed]
                .iter()
                .zip(&args[..fixed])
                .all(|(param, arg)| program_like_assign(arg, &param.ty))
            {
                return false;
            }
            if args.len() == method.params.len()
                && program_like_assign(&args[fixed], &method.params[fixed].ty)
            {
                return false;
            }
            args[fixed..]
                .iter()
                .all(|arg| program_like_assign(arg, element))
        })
    } else {
        None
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
    MethodCall { arg_count: usize },
}

#[derive(Debug, Clone)]
struct SuperAccessSite {
    class: String,
    target: String,
    name: String,
    kind: SuperSiteKind,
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
            if let Expr::Field { receiver, name, .. } = lhs.as_ref()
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
                });
                collect_super_sites_expr(rhs, class, out);
                return;
            }
            collect_super_sites_expr(lhs, class, out);
            collect_super_sites_expr(rhs, class, out);
        }
        Expr::Field { receiver, name, .. } => {
            if let Expr::QualifiedSuper(target, _) = receiver.as_ref() {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::FieldGet,
                });
            } else {
                collect_super_sites_expr(receiver, class, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Field { receiver, name, .. } = callee.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::MethodCall {
                        arg_count: args.len(),
                    },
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

fn reachable_from_outer(class: &ClassDecl, ancestor: &str, classes: &[ClassDecl]) -> bool {
    let mut current = class.outer.clone();
    let mut guard = 0;
    while let Some(name) = current {
        guard += 1;
        if guard > 32 {
            break;
        }
        if name == ancestor {
            return true;
        }
        let Some(outer) = classes.iter().find(|item| item.internal_name == name) else {
            break;
        };
        current = outer.outer.clone();
    }
    false
}

fn compute_class_captures(index: usize, classes: &[ClassDecl]) -> Vec<CaptureVar> {
    let class = &classes[index];
    let mut start_owner: Option<String> = None;
    let mut start_name: Option<String> = None;
    let mut start_desc: Option<String> = None;
    if class.is_local {
        if let Some((owner, name, desc)) = &class.enclosing_method {
            start_owner = Some(owner.clone());
            start_name = Some(name.clone());
            start_desc = Some(desc.clone());
        }
    }
    let mut extra_ancestors: Vec<usize> = Vec::new();
    {
        let mut current = class.outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let Some(position) = classes.iter().position(|item| item.internal_name == name) else {
                break;
            };
            let outer = &classes[position];
            if start_owner.is_none() && outer.is_local {
                if let Some((owner, method_name, method_desc)) = &outer.enclosing_method {
                    start_owner = Some(owner.clone());
                    start_name = Some(method_name.clone());
                    start_desc = Some(method_desc.clone());
                }
            }
            extra_ancestors.push(position);
            if start_owner.is_some() && outer.is_local {
                break;
            }
            current = outer.outer.clone();
        }
    }
    let (Some(mut current_owner), Some(mut current_name), Some(mut current_desc)) =
        (start_owner, start_name, start_desc)
    else {
        return Vec::new();
    };
    let mut candidates: BTreeMap<String, JType> = BTreeMap::new();
    let mut add_candidate = |name: &str, ty: &JType| {
        if !name.is_empty() {
            candidates
                .entry(name.to_string())
                .or_insert_with(|| ty.clone());
        }
    };
    for &position in &extra_ancestors {
        for cap in &classes[position].captured_vars {
            add_candidate(&cap.source, &cap.ty);
        }
    }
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
            for param in &method.params {
                add_candidate(&param.name, &param.ty);
            }
            if let Some(body) = &method.body {
                let mut locals = Vec::new();
                collect_stmt_local_decls_block(body, &mut locals);
                for (name, ty) in locals {
                    add_candidate(&name, &ty);
                }
            }
        }
        for cap in &owner.captured_vars {
            add_candidate(&cap.source, &cap.ty);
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
    if candidates.is_empty() {
        return Vec::new();
    }
    let mut names: Vec<String> = Vec::new();
    for other_index in 0..classes.len() {
        let other = &classes[other_index];
        if other_index != index && !reachable_from_outer(other, &class.internal_name, classes) {
            continue;
        }
        let mut source_fields: BTreeSet<String> = BTreeSet::new();
        for field in &other.fields {
            if field.flags & ACC_SYNTHETIC == 0 {
                source_fields.insert(field.name.clone());
            }
        }
        for item in other.static_init.iter().chain(other.instance_init.iter()) {
            match item {
                InitItem::Field { expr, .. } => {
                    let excluded = source_fields.clone();
                    collect_capture_refs_expr(expr, &candidates, &excluded, &mut names);
                }
                InitItem::Block(block) => {
                    let mut excluded = source_fields.clone();
                    collect_stmt_local_names(block, &mut excluded);
                    collect_capture_refs_block(block, &candidates, &excluded, &mut names);
                }
            }
        }
        for method in &other.methods {
            let Some(body) = &method.body else {
                continue;
            };
            let mut excluded = source_fields.clone();
            for param in &method.params {
                if !param.name.is_empty() {
                    excluded.insert(param.name.clone());
                }
            }
            collect_stmt_local_names(body, &mut excluded);
            collect_capture_refs_block(body, &candidates, &excluded, &mut names);
        }
    }
    let mut result: Vec<CaptureVar> = Vec::new();
    let mut proxy_names: BTreeSet<String> = BTreeSet::new();
    for name in names {
        if result.iter().any(|cap| cap.source == name) {
            continue;
        }
        let Some(ty) = candidates.get(&name) else {
            continue;
        };
        let mut field = format!("val${name}");
        let mut suffix = 1;
        while !proxy_names.insert(field.clone()) {
            field = format!("val${name}${suffix}");
            suffix += 1;
        }
        result.push(CaptureVar {
            source: name,
            field,
            ty: ty.clone(),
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

fn collect_stmt_local_decls_block(block: &Block, out: &mut Vec<(String, JType)>) {
    for statement in &block.statements {
        collect_stmt_local_decls(statement, out);
    }
}

fn collect_stmt_local_decls(statement: &Stmt, out: &mut Vec<(String, JType)>) {
    match statement {
        Stmt::Block(block) => collect_stmt_local_decls_block(block, out),
        Stmt::LocalVar {
            ty,
            declarations,
            flags,
            ..
        } => {
            for declaration in declarations {
                if flags & ACC_FINAL != 0 && declaration.init.as_ref().is_some_and(is_const_expr) {
                    continue;
                }
                let mut declared_ty = ty.clone();
                for _ in 0..declaration.dims {
                    declared_ty = JType::Array(alloc::boxed::Box::new(declared_ty));
                }
                if matches!(&declared_ty, JType::Object(name) if name == "var")
                    && let Some(init) = &declaration.init
                {
                    declared_ty = simple_local_type(init);
                }
                out.push((declaration.name.clone(), declared_ty));
            }
        }
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_stmt_local_decls(then_branch, out);
            if let Some(else_branch) = else_branch {
                collect_stmt_local_decls(else_branch, out);
            }
        }
        Stmt::While { body, .. } | Stmt::DoWhile { body, .. } => {
            collect_stmt_local_decls(body, out);
        }
        Stmt::For { init, body, .. } => {
            for stmt in init {
                collect_stmt_local_decls(stmt, out);
            }
            collect_stmt_local_decls(body, out);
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
            out.push((var_name.clone(), ty));
            collect_stmt_local_decls(body, out);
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
                    out.push((name.clone(), ty));
                }
            }
            collect_stmt_local_decls_block(body, out);
            for catch in catches {
                out.push((catch.name.clone(), catch.ty.clone()));
                collect_stmt_local_decls_block(&catch.body, out);
            }
            if let Some(finally) = finally {
                collect_stmt_local_decls_block(finally, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for case in cases {
                for statement in &case.statements {
                    collect_stmt_local_decls(statement, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_stmt_local_names(block: &Block, out: &mut BTreeSet<String>) {
    let mut locals = Vec::new();
    collect_stmt_local_decls_block(block, &mut locals);
    for (name, _) in locals {
        out.insert(name);
    }
}

fn candidate_contains(candidates: &BTreeMap<String, JType>, name: &str) -> bool {
    candidates.contains_key(name)
}

fn collect_capture_refs_block(
    block: &Block,
    candidates: &BTreeMap<String, JType>,
    excluded: &BTreeSet<String>,
    out: &mut Vec<String>,
) {
    for statement in &block.statements {
        collect_capture_refs_stmt(statement, candidates, excluded, out);
    }
}

fn collect_capture_refs_stmt(
    statement: &Stmt,
    candidates: &BTreeMap<String, JType>,
    excluded: &BTreeSet<String>,
    out: &mut Vec<String>,
) {
    match statement {
        Stmt::Block(block) => collect_capture_refs_block(block, candidates, excluded, out),
        Stmt::LocalVar { declarations, .. } => {
            for declaration in declarations {
                if let Some(init) = &declaration.init {
                    collect_capture_refs_expr(init, candidates, excluded, out);
                }
            }
        }
        Stmt::Expr { expr, .. } => collect_capture_refs_expr(expr, candidates, excluded, out),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                collect_capture_refs_expr(value, candidates, excluded, out);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            collect_capture_refs_expr(cond, candidates, excluded, out);
            collect_capture_refs_stmt(then_branch, candidates, excluded, out);
            if let Some(else_branch) = else_branch {
                collect_capture_refs_stmt(else_branch, candidates, excluded, out);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_capture_refs_expr(cond, candidates, excluded, out);
            collect_capture_refs_stmt(body, candidates, excluded, out);
        }
        Stmt::DoWhile { body, cond, .. } => {
            collect_capture_refs_stmt(body, candidates, excluded, out);
            collect_capture_refs_expr(cond, candidates, excluded, out);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for stmt in init {
                collect_capture_refs_stmt(stmt, candidates, excluded, out);
            }
            if let Some(cond) = cond {
                collect_capture_refs_expr(cond, candidates, excluded, out);
            }
            for expr in update {
                collect_capture_refs_expr(expr, candidates, excluded, out);
            }
            collect_capture_refs_stmt(body, candidates, excluded, out);
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            collect_capture_refs_expr(iterable, candidates, excluded, out);
            collect_capture_refs_stmt(body, candidates, excluded, out);
        }
        Stmt::Throw { value, .. } => collect_capture_refs_expr(value, candidates, excluded, out),
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(init) = &resource.init {
                    collect_capture_refs_expr(init, candidates, excluded, out);
                }
            }
            collect_capture_refs_block(body, candidates, excluded, out);
            for catch in catches {
                collect_capture_refs_block(&catch.body, candidates, excluded, out);
            }
            if let Some(finally) = finally {
                collect_capture_refs_block(finally, candidates, excluded, out);
            }
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            collect_capture_refs_expr(selector, candidates, excluded, out);
            for case in cases {
                for statement in &case.statements {
                    collect_capture_refs_stmt(statement, candidates, excluded, out);
                }
            }
        }
        Stmt::Assert { cond, message, .. } => {
            collect_capture_refs_expr(cond, candidates, excluded, out);
            if let Some(message) = message {
                collect_capture_refs_expr(message, candidates, excluded, out);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
    }
}

fn collect_capture_refs_expr(
    expr: &Expr,
    candidates: &BTreeMap<String, JType>,
    excluded: &BTreeSet<String>,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Name(name, _) => {
            if !excluded.contains(name) && candidate_contains(candidates, name) {
                out.push(name.clone());
            }
        }
        Expr::Field { receiver, .. } => {
            collect_capture_refs_expr(receiver, candidates, excluded, out)
        }
        Expr::Call { callee, args, .. } => {
            match callee.as_ref() {
                Expr::Name(..) => {}
                Expr::Field { receiver, .. } => {
                    collect_capture_refs_expr(receiver, candidates, excluded, out)
                }
                other => collect_capture_refs_expr(other, candidates, excluded, out),
            }
            for arg in args {
                collect_capture_refs_expr(arg, candidates, excluded, out);
            }
        }
        Expr::New { receiver, args, .. } => {
            if let Some(receiver) = receiver {
                collect_capture_refs_expr(receiver, candidates, excluded, out);
            }
            for arg in args {
                collect_capture_refs_expr(arg, candidates, excluded, out);
            }
        }
        Expr::NewArray { dims, init, .. } => {
            for dim in dims.iter().flatten() {
                collect_capture_refs_expr(dim, candidates, excluded, out);
            }
            if let Some(init) = init {
                for item in init {
                    collect_capture_refs_expr(item, candidates, excluded, out);
                }
            }
        }
        Expr::ArrayAccess { array, index, .. } => {
            collect_capture_refs_expr(array, candidates, excluded, out);
            collect_capture_refs_expr(index, candidates, excluded, out);
        }
        Expr::ArrayInit { elements, .. } => {
            for element in elements {
                collect_capture_refs_expr(element, candidates, excluded, out);
            }
        }
        Expr::Instanceof { value, .. } => {
            collect_capture_refs_expr(value, candidates, excluded, out)
        }
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
            collect_capture_refs_expr(expr, candidates, excluded, out)
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_capture_refs_expr(lhs, candidates, excluded, out);
            collect_capture_refs_expr(rhs, candidates, excluded, out);
        }
        Expr::Assign { lhs, rhs, .. } => {
            collect_capture_refs_expr(lhs, candidates, excluded, out);
            collect_capture_refs_expr(rhs, candidates, excluded, out);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            collect_capture_refs_expr(cond, candidates, excluded, out);
            collect_capture_refs_expr(then_expr, candidates, excluded, out);
            collect_capture_refs_expr(else_expr, candidates, excluded, out);
        }
        _ => {}
    }
}
