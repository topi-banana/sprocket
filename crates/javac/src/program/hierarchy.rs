use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldLookup {
    None,
    Found { is_static: bool },
    Blocked,
}

pub(crate) fn lookup_field_with_hierarchy(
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

pub(crate) fn lookup_field_start(
    start_idx: usize,
    name: &str,
    classes: &[ClassDecl],
) -> FieldLookup {
    let mut visited = BTreeSet::new();
    lookup_field_with_hierarchy(start_idx, name, classes, 0, &mut visited)
}

pub(crate) fn lookup_method_with_hierarchy(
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

pub(crate) fn lookup_method_start(
    start_idx: usize,
    name: &str,
    classes: &[ClassDecl],
) -> Option<bool> {
    let mut visited = BTreeSet::new();
    lookup_method_with_hierarchy(start_idx, name, classes, 0, &mut visited)
}

pub(crate) fn resolve_outer_target(
    class: &ClassDecl,
    name: &str,
    classes: &[ClassDecl],
) -> Option<String> {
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
