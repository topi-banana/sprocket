use super::*;

pub(crate) fn pick_overload(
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

pub(crate) fn best_return_candidate<'a>(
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

pub(crate) fn wrapper_class_for_primitive(ty: &JType) -> Option<&'static str> {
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

pub(crate) fn primitive_for_wrapper(name: &str) -> Option<JType> {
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

pub(crate) fn expanded_varargs_param(method: &MethodDecl, index: usize) -> JType {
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

pub(crate) fn varargs_more_specific(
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
