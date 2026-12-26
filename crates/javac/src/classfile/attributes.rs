use super::*;

pub(crate) fn write_class_attributes(
    program: &Program,
    class: &ClassDecl,
    bootstraps: &[BootstrapMethod],
    pool: &mut ConstantPool,
    inner_builder: &mut InnerBuilder,
    cp_scan: &mut usize,
) -> (Vec<u8>, u16) {
    let mut class_attributes = Vec::new();
    let mut class_attribute_count = 0u16;
    if let Some(signature) = &class.signature {
        inner_builder.add_signature(program, signature);
        let name = pool.utf8("Signature");
        let signature_index = pool.utf8(signature);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, signature_index);
        class_attribute_count += 1;
    }
    {
        let name = pool.utf8("SourceFile");
        let source_file = pool.utf8(&class.source_file);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, source_file);
        class_attribute_count += 1;
    }
    if class.deprecated {
        let name = pool.utf8("Deprecated");
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 0);
        class_attribute_count += 1;
    }
    add_annotation_inner_names(
        inner_builder,
        program,
        &class.annotations,
        &class.invisible_annotations,
    );
    annotation_attributes(
        pool,
        &mut class_attributes,
        &mut class_attribute_count,
        &class.annotations,
        &class.invisible_annotations,
    );
    if let Some((enclosing_class, method_name, method_desc)) = &class.enclosing_method {
        let name = pool.utf8("EnclosingMethod");
        let class_index = pool.class(enclosing_class);
        inner_builder.add_name(program, enclosing_class);
        let method_index = if method_name.is_empty() || method_desc.is_empty() {
            0
        } else {
            pool.name_and_type(method_name, method_desc)
        };
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 4);
        push_u2(&mut class_attributes, class_index);
        push_u2(&mut class_attributes, method_index);
        class_attribute_count += 1;
    }
    if !class.nest_members.is_empty() {
        let name = pool.utf8("NestMembers");
        let member_indices: Vec<u16> = class
            .nest_members
            .iter()
            .map(|member| {
                inner_builder.add_name(program, member);
                pool.class(member)
            })
            .collect();
        let mut body = Vec::new();
        push_u2(&mut body, member_indices.len() as u16);
        for index in member_indices {
            push_u2(&mut body, index);
        }
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
    }
    if let Some(host) = &class.nest_host {
        let name = pool.utf8("NestHost");
        let host_index = pool.class(host);
        inner_builder.add_name(program, host);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, host_index);
        class_attribute_count += 1;
    }
    if !class.permitted_subclasses.is_empty() {
        let name = pool.utf8("PermittedSubclasses");
        let subclass_indices: Vec<u16> = class
            .permitted_subclasses
            .iter()
            .map(|subclass| {
                inner_builder.add_name(program, subclass);
                pool.class(subclass)
            })
            .collect();
        let mut body = Vec::new();
        push_u2(&mut body, subclass_indices.len() as u16);
        for index in subclass_indices {
            push_u2(&mut body, index);
        }
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
    }
    if !bootstraps.is_empty() {
        let name = pool.utf8("BootstrapMethods");
        let mut body = Vec::new();
        push_u2(&mut body, bootstraps.len() as u16);
        const TYPE_SWITCH_DESCRIPTOR: &str = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";
        let all_concat = bootstraps
            .iter()
            .all(|bootstrap| matches!(bootstrap, BootstrapMethod::StringConcat { .. }));
        if all_concat {
            let recipe_indices: Vec<u16> = bootstraps
                .iter()
                .map(|bootstrap| match bootstrap {
                    BootstrapMethod::StringConcat { recipe } => pool.string(recipe),
                    BootstrapMethod::TypeSwitch { .. } => 0,
                })
                .collect();
            let method_ref = pool.method_handle(
                6,
                "java/lang/invoke/StringConcatFactory",
                "makeConcatWithConstants",
                STRING_CONCAT_DESCRIPTOR,
            );
            for recipe_index in recipe_indices {
                push_u2(&mut body, method_ref);
                push_u2(&mut body, 1);
                push_u2(&mut body, recipe_index);
            }
        } else {
            let mut prepared: Vec<(u16, Vec<u16>)> = Vec::new();
            for bootstrap in bootstraps {
                match bootstrap {
                    BootstrapMethod::StringConcat { recipe } => {
                        let recipe_index = pool.string(recipe);
                        let method_ref = pool.method_handle(
                            6,
                            "java/lang/invoke/StringConcatFactory",
                            "makeConcatWithConstants",
                            STRING_CONCAT_DESCRIPTOR,
                        );
                        prepared.push((method_ref, vec![recipe_index]));
                    }
                    BootstrapMethod::TypeSwitch { args } => {
                        let arg_indices: Vec<u16> =
                            args.iter().map(|arg| pool.string(arg)).collect();
                        let method_ref = pool.method_handle(
                            6,
                            "java/lang/runtime/SwitchBootstraps",
                            "typeSwitch",
                            TYPE_SWITCH_DESCRIPTOR,
                        );
                        prepared.push((method_ref, arg_indices));
                    }
                }
            }
            for (method_ref, arg_indices) in prepared {
                push_u2(&mut body, method_ref);
                push_u2(&mut body, arg_indices.len() as u16);
                for arg_index in arg_indices {
                    push_u2(&mut body, arg_index);
                }
            }
        }
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
        inner_builder.add_cp_since(program, pool, cp_scan);
    }
    inner_builder.add_cp_since(program, pool, cp_scan);
    inner_builder.write_entries(pool, &mut class_attributes, &mut class_attribute_count);
    (class_attributes, class_attribute_count)
}
