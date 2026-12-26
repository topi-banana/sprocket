use super::*;

pub(crate) fn add_interface_assertion_helpers(classes: &mut Vec<ClassDecl>) {
    // Synthetic assertion helper classes for interfaces with assertions.
    let mut group_start = 0usize;
    while group_start < classes.len() {
        let top_internal = classes[group_start].internal_name.clone();
        let mut group_end = group_start + 1;
        while group_end < classes.len() {
            let owned = classes[group_end]
                .nest_host
                .as_deref()
                .is_some_and(|host| host == top_internal)
                || classes[group_end].outer.as_deref().is_some_and(|outer| {
                    outer == top_internal || outer.starts_with(&format!("{top_internal}$"))
                });
            if !owned {
                break;
            }
            group_end += 1;
        }
        let mut first_line: Option<u32> = None;
        for class in &classes[group_start..group_end] {
            if class.flags & ACC_INTERFACE != 0 && class.has_assertions {
                if let Some(line) = first_assert_line_class(class) {
                    first_line = Some(first_line.map_or(line, |old| old.min(line)));
                }
            }
        }
        if let Some(line) = first_line {
            let mut suffix = 1usize;
            let helper_internal = loop {
                let candidate = format!("{top_internal}${suffix}");
                if classes.iter().any(|class| class.internal_name == candidate) {
                    suffix += 1;
                } else {
                    break candidate;
                }
            };
            let template = classes[group_start].clone();
            for class in classes[group_start..group_end].iter_mut() {
                if class.flags & ACC_INTERFACE != 0 && class.has_assertions {
                    class.assertions_disabled_owner = Some(helper_internal.clone());
                }
            }
            classes[group_start]
                .nest_members
                .insert(0, helper_internal.clone());
            classes.push(ClassDecl {
                name: String::new(),
                internal_name: helper_internal.clone(),
                flags: ACC_SUPER | ACC_SYNTHETIC,
                super_name: "java/lang/Object".into(),
                interfaces: Vec::new(),
                fields: vec![FieldDecl {
                    name: "$assertionsDisabled".into(),
                    ty: JType::Boolean,
                    flags: ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
                    constant: None,
                    constant_init: None,
                    signature: None,
                    annotations: Vec::new(),
                    invisible_annotations: Vec::new(),
                    deprecated: false,
                }],
                methods: Vec::new(),
                static_init: Vec::new(),
                instance_init: Vec::new(),
                line,
                start_line: line,
                source_file: template.source_file.clone(),
                package: template.package.clone(),
                imports: template.imports.clone(),
                wildcard_imports: template.wildcard_imports.clone(),
                declared: template.declared.clone(),
                static_imports: template.static_imports.clone(),
                static_wildcard_imports: template.static_wildcard_imports.clone(),
                signature: None,
                is_sealed: false,
                permitted_subclasses: Vec::new(),
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
                outer: Some(top_internal.clone()),
                outer_field: None,
                needs_outer_field: false,
                inner_name: Some(String::new()),
                inner_flags: ACC_STATIC | ACC_SYNTHETIC,
                nest_host: Some(top_internal.clone()),
                nest_members: Vec::new(),
                enum_constants: Vec::new(),
                has_assertions: true,
                assertions_disabled_owner: None,
                assertions_status_class: Some(top_internal.clone()),
                is_local: true,
                enclosing_method: Some((top_internal.clone(), String::new(), String::new())),
                enum_switch_maps: Vec::new(),
                captured_vars: Vec::new(),
                local_constants: BTreeMap::new(),
            });
        }
        group_start = group_end;
    }
}
