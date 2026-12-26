use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_accessor(
    target_internal: &str,
    target_class: &ClassDecl,
    member_owner: String,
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
    generated_methods: &mut BTreeMap<(String, String), bool>,
) -> QualifiedSuperAccessor {
    let is_method = matches!(kind, AccessorKind::MethodCall);
    let anum = if member_owner != target_internal {
        let value = *next_anum;
        *next_anum += 1;
        value
    } else {
        let key = (
            target_internal.to_string(),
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
    let accessor_name = alloc::format!("access${}{}{}", anum, acode / 10, acode % 10);
    let mut params = Vec::new();
    if !member_static {
        params.push(JType::Object(target_internal.to_string()));
    }
    params.extend(extra_params);
    let accessor = QualifiedSuperAccessor {
        acc_owner: target_internal.to_string(),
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
            acc_owner: target_internal.to_string(),
            member_owner,
            member_name,
            member_desc,
            member_ty,
            member_static,
            kind,
        }),
    };
    let key = (target_internal.to_string(), accessor_name);
    if generated_methods.insert(key, true).is_none() {
        additions.push((target_internal.to_string(), method));
    }
    accessor
}
