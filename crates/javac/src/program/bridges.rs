use super::*;

fn gtype_alpha_eq(
    left: &sprocket_semantic::generic::GType,
    right: &sprocket_semantic::generic::GType,
    left_map: &BTreeMap<String, usize>,
    right_map: &BTreeMap<String, usize>,
) -> bool {
    use sprocket_semantic::generic::GType;
    match (left, right) {
        (GType::Void, GType::Void) | (GType::Null, GType::Null) => true,
        (GType::Primitive(a), GType::Primitive(b)) => a == b,
        (
            GType::Object {
                name: an,
                args: left_args,
            },
            GType::Object {
                name: bn,
                args: right_args,
            },
        ) => {
            an == bn
                && left_args.len() == right_args.len()
                && left_args
                    .iter()
                    .zip(right_args)
                    .all(|(a, b)| gtype_alpha_eq(a, b, left_map, right_map))
        }
        (GType::Array(a), GType::Array(b)) => gtype_alpha_eq(a, b, left_map, right_map),
        (GType::TypeVar(a), GType::TypeVar(b)) => match (left_map.get(a), right_map.get(b)) {
            (Some(x), Some(y)) => x == y,
            (None, None) => a == b,
            _ => false,
        },
        (
            GType::Wildcard {
                upper: au,
                lower: al,
            },
            GType::Wildcard {
                upper: bu,
                lower: bl,
            },
        ) => {
            gtype_alpha_eq(au, bu, left_map, right_map)
                && match (al, bl) {
                    (Some(a), Some(b)) => gtype_alpha_eq(a, b, left_map, right_map),
                    (None, None) => true,
                    _ => false,
                }
        }
        (GType::Intersection(a), GType::Intersection(b)) => {
            a.len() == b.len()
                && a.iter().all(|left_bound| {
                    b.iter().any(|right_bound| {
                        gtype_alpha_eq(left_bound, right_bound, left_map, right_map)
                    })
                })
        }
        _ => false,
    }
}

pub(crate) fn signatures_override_equiv(bridge: &MethodDecl, target: &MethodDecl) -> bool {
    let (Some(bridge_sig), Some(target_sig)) = (&bridge.signature, &target.signature) else {
        return false;
    };
    let bridge_generic = sprocket_semantic::generic::parse_method_signature(bridge_sig);
    let target_generic = sprocket_semantic::generic::parse_method_signature(target_sig);
    if bridge_generic.type_params.len() != target_generic.type_params.len() {
        return false;
    }
    let bridge_map: BTreeMap<String, usize> = bridge_generic
        .type_params
        .iter()
        .enumerate()
        .map(|(index, (name, _))| (name.clone(), index))
        .collect();
    let target_map: BTreeMap<String, usize> = target_generic
        .type_params
        .iter()
        .enumerate()
        .map(|(index, (name, _))| (name.clone(), index))
        .collect();
    for ((_, left_bound), (_, right_bound)) in bridge_generic
        .type_params
        .iter()
        .zip(&target_generic.type_params)
    {
        if !gtype_alpha_eq(left_bound, right_bound, &bridge_map, &target_map) {
            return false;
        }
    }
    bridge_generic.params.len() == target_generic.params.len()
        && bridge_generic
            .params
            .iter()
            .zip(&target_generic.params)
            .all(|(left, right)| gtype_alpha_eq(left, right, &bridge_map, &target_map))
        && gtype_alpha_eq(
            &bridge_generic.ret,
            &target_generic.ret,
            &bridge_map,
            &target_map,
        )
}

fn gtype_has_type_var(gtype: &sprocket_semantic::generic::GType) -> bool {
    use sprocket_semantic::generic::GType;
    match gtype {
        GType::TypeVar(_) => true,
        GType::Array(element) => gtype_has_type_var(element),
        GType::Object { args, .. } => args.iter().any(gtype_has_type_var),
        GType::Wildcard { upper, lower } => {
            gtype_has_type_var(upper) || lower.as_deref().is_some_and(gtype_has_type_var)
        }
        GType::Intersection(bounds) => bounds.iter().any(gtype_has_type_var),
        _ => false,
    }
}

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
    if signatures_override_equiv(bridge, target) {
        return true;
    }
    let super_generic_params = bridge
        .signature
        .as_deref()
        .map(sprocket_semantic::generic::parse_method_signature)
        .map(|generic| generic.params);
    let params_ok = bridge.params.iter().zip(&target.params).enumerate().all(
        |(index, (super_param, sub_param))| {
            if super_param.ty == sub_param.ty {
                true
            } else if super_param.ty.is_reference() && sub_param.ty.is_reference() {
                let generic_param = super_generic_params
                    .as_ref()
                    .and_then(|params| params.get(index))
                    .is_some_and(gtype_has_type_var);
                generic_param && is_subtype(&sub_param.ty, &super_param.ty, classes)
            } else {
                false
            }
        },
    );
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

fn gtype_contains_any_typevar(gty: &sprocket_semantic::generic::GType, names: &[String]) -> bool {
    use sprocket_semantic::generic::GType;
    match gty {
        GType::TypeVar(name) => names.iter().any(|item| item == name),
        GType::Object { args, .. } => args
            .iter()
            .any(|arg| gtype_contains_any_typevar(arg, names)),
        GType::Array(element) => gtype_contains_any_typevar(element, names),
        GType::Wildcard { upper, lower } => {
            gtype_contains_any_typevar(upper, names)
                || lower
                    .as_ref()
                    .is_some_and(|lower| gtype_contains_any_typevar(lower, names))
        }
        GType::Intersection(bounds) => bounds
            .iter()
            .any(|bound| gtype_contains_any_typevar(bound, names)),
        _ => false,
    }
}

fn class_method_uses_class_typevar(method: &MethodDecl, classes: &[ClassDecl]) -> bool {
    let Some(signature) = &method.signature else {
        return false;
    };
    let Some(declaring) = classes.iter().find(|class| {
        class
            .methods
            .iter()
            .any(|candidate| core::ptr::eq(candidate, method))
    }) else {
        return false;
    };
    let Some(class_signature) = &declaring.signature else {
        return false;
    };
    let class_generic = sprocket_semantic::generic::parse_class_signature(class_signature);
    let method_generic = sprocket_semantic::generic::parse_method_signature(signature);
    if method_generic.type_params.is_empty() && class_generic.type_params.is_empty() {
        return false;
    }
    let method_param_names: Vec<String> = method_generic
        .type_params
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    let relevant_class_names: Vec<String> = class_generic
        .type_params
        .iter()
        .map(|(name, _)| name.clone())
        .filter(|name| !method_param_names.contains(name))
        .collect();
    if relevant_class_names.is_empty() {
        return false;
    }
    method_generic
        .params
        .iter()
        .chain(core::iter::once(&method_generic.ret))
        .any(|gty| gtype_contains_any_typevar(gty, &relevant_class_names))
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
        let generic_bridge = class_method_uses_class_typevar(class_method, classes)
            && class_method
                .params
                .iter()
                .zip(&interface_method.params)
                .all(|(left, right)| {
                    left.ty == right.ty
                        || (left.ty.is_reference()
                            && right.ty.is_reference()
                            && (is_subtype(&right.ty, &left.ty, classes)
                                || is_subtype(&left.ty, &right.ty, classes)))
                });
        if !generic_bridge {
            return false;
        }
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
