use super::*;

pub(crate) fn enclosing_method_chain(index: usize, classes: &[ClassDecl]) -> Vec<(usize, usize)> {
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

pub(crate) fn build_outer_scopes(class: &ClassDecl, classes: &[ClassDecl]) -> Vec<Vec<VarBinding>> {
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

pub(crate) fn class_has_source_field_in_hierarchy(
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

pub(crate) fn field_shadows_name(
    field_chain: &[String],
    name: &str,
    classes: &[ClassDecl],
) -> bool {
    for class_name in field_chain {
        let mut visited = BTreeSet::new();
        if class_has_source_field_in_hierarchy(class_name, name, classes, &mut visited) {
            return true;
        }
    }
    false
}

pub(crate) fn class_field_chain(index: usize, classes: &[ClassDecl]) -> Vec<String> {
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
