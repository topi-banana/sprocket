use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::model::{
    ACC_BRIDGE, ACC_INTERFACE, ACC_PRIVATE, ACC_STATIC, ACC_SYNTHETIC, Block, BridgeInfo,
    ClassDecl, ConstValue, Expr, InitItem, JType, MethodDecl, Param, Stmt,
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
pub(crate) struct MethodInfo {
    pub owner: String,
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub return_ty: JType,
    pub params: Vec<JType>,
    #[allow(dead_code)]
    pub is_constructor: bool,
}

pub(crate) struct Program {
    pub classes: Vec<ClassDecl>,
    pub index: BTreeMap<String, usize>,
}

impl Program {
    pub(crate) fn new(mut classes: Vec<ClassDecl>) -> Self {
        let needs: Vec<bool> = classes
            .iter()
            .map(|class| class.outer_field.is_some() && class_uses_outer(class, &classes))
            .collect();
        for (class, needs_field) in classes.iter_mut().zip(needs) {
            class.needs_outer_field = needs_field;
            if !needs_field {
                class
                    .fields
                    .retain(|field| !(field.name == "this$0" && field.flags & 0x1000 != 0));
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
        Self { classes, index }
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
        let mut current = Some(class_name.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let Some(class) = self.class_by_internal(&name) else {
                break;
            };
            if let Some(info) = pick_overload(&class.internal_name, class, method_name, args, false)
            {
                return Some(info);
            }
            current = Some(class.super_name.clone());
        }
        None
    }

    pub(crate) fn resolve_constructor(
        &self,
        class_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        let class = self.class_by_internal(class_name)?;
        pick_overload(&class.internal_name, class, "<init>", args, true)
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
    let Some(interface) = find_class(classes, interface_name) else {
        return;
    };
    for method in &interface.methods {
        if !method.is_constructor && method.flags & ACC_STATIC == 0 {
            out.push(method.clone());
        }
    }
    for parent in &interface.interfaces {
        collect_interface_methods(parent, classes, out, visited);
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
    while current != "java/lang/Object" && guard < 32 {
        guard += 1;
        let Some(parent) = find_class(classes, &current) else {
            break;
        };
        superclasses.push(parent.clone());
        for method in &parent.methods {
            if !method.is_constructor && method.flags & ACC_STATIC == 0 {
                super_methods.push(method.clone());
            }
        }
        current = parent.super_name.clone();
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
                        seen.push(key);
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
    result
}

fn class_uses_outer(class: &ClassDecl, classes: &[ClassDecl]) -> bool {
    let has_qualified_this = class
        .methods
        .iter()
        .filter_map(|method| method.body.as_ref())
        .any(|body| block_uses_qualified_this(body, &class.name));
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
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty => false,
    }
}

fn expr_uses_qualified_this(expr: &Expr, class_name: &str) -> bool {
    match expr {
        Expr::QualifiedThis(name, _) => name != class_name,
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
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty => false,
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
    let candidates: Vec<&MethodDecl> = all
        .iter()
        .copied()
        .filter(|method| method.params.len() == args.len())
        .collect();
    let program_like_assign = |from: &JType, to: &JType| simple_assignable(from, to);
    let exact = candidates.iter().copied().find(|method| {
        method
            .params
            .iter()
            .zip(args)
            .all(|(param, arg)| &param.ty == arg)
    });
    let widening = candidates.iter().copied().find(|method| {
        method
            .params
            .iter()
            .zip(args)
            .all(|(param, arg)| program_like_assign(arg, &param.ty))
    });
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
        is_constructor: selected.is_constructor,
    })
}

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
        (JType::Object(_), JType::Object(name)) => name == "java/lang/Object",
        (JType::Array(_), JType::Object(name)) => {
            name == "java/lang/Object"
                || name == "java/lang/Cloneable"
                || name == "java/io/Serializable"
        }
        (JType::Array(a), JType::Array(b)) => simple_assignable(a, b),
        _ => false,
    }
}
