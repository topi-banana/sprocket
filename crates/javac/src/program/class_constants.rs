use super::*;

pub(crate) fn compute_class_constants(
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
