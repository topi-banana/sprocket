use super::*;

pub(crate) fn method_compatible(
    bridge: &MethodDecl,
    target: &MethodDecl,
    classes: &[ClassDecl],
) -> bool {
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

pub(crate) fn make_bridge(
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

pub(crate) fn make_accessibility_bridge(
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

pub(crate) fn class_method_overrides_interface(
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

pub(crate) fn method_compatible_inherited(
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

pub(crate) fn superclass_satisfies(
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
