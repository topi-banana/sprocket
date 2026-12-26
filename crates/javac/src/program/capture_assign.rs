use super::*;

pub(crate) fn assign_captured_vars(classes: &mut [ClassDecl]) {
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
