use super::*;

pub(crate) fn jdk_method_info(
    sig: &'static sprocket_jdk::table::MethodSig,
    owner: &str,
) -> MethodInfo {
    let params = jtypes_from_descriptor(sig.params);
    let return_ty = jtype_from_descriptor(sig.ret);
    let mut flags = 0u16;
    if sig.is_static {
        flags |= ACC_STATIC;
    }
    if sig.is_interface {
        flags |= sprocket_semantic::model::ACC_INTERFACE;
    }
    if sig.is_varargs {
        flags |= sprocket_semantic::model::ACC_VARARGS;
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

pub(crate) fn method_candidates(program: &Program, start: &str, name: &str) -> Vec<MethodInfo> {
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
                if !constructor
                    && !is_start
                    && method.flags & ACC_STATIC != 0
                    && class.flags & sprocket_semantic::model::ACC_INTERFACE != 0
                {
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
        } else if let Some(info) = sprocket_jdk::class_info(&current) {
            for sig in sprocket_jdk::methods_named(&current, name) {
                if !constructor && !is_start && sig.is_static && info.is_interface {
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

pub(crate) fn choose_method(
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

pub(crate) fn varargs_arg_compatible(program: &Program, arg: &JType, element: &JType) -> bool {
    assignable_with_boxing(arg, element, program.classes_slice())
}

pub(crate) fn external_method_info(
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
