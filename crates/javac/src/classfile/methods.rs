use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_methods(
    program: &Program,
    class: &ClassDecl,
    options: &CompileOptions,
    compiled_methods: &[CompiledMethod],
    pool: &mut ConstantPool,
    inner_builder: &mut InnerBuilder,
    cp_scan: &mut usize,
) -> Vec<u8> {
    let mut methods_bytes = Vec::new();
    push_u2(&mut methods_bytes, compiled_methods.len() as u16);
    for method in compiled_methods {
        let name_index = pool.utf8(&method.name);
        inner_builder.add_descriptor(program, &method.descriptor);
        let descriptor_index = pool.utf8(&method.descriptor);
        let mut attributes = Vec::new();
        let mut attribute_count = 0u16;
        let no_code = method.flags & (ACC_ABSTRACT | ACC_NATIVE) != 0;
        if !no_code {
            let code_attribute_name = pool.utf8("Code");
            let mut code_attributes = Vec::new();
            let mut code_attribute_count = 0u16;
            if !method.line_table.is_empty() {
                let name = pool.utf8("LineNumberTable");
                let mut body = Vec::new();
                push_u2(&mut body, method.line_table.len() as u16);
                for &(pc, line) in &method.line_table {
                    push_u2(&mut body, pc);
                    push_u2(&mut body, line);
                }
                push_u2(&mut code_attributes, name);
                push_u4(&mut code_attributes, body.len() as u32);
                code_attributes.extend_from_slice(&body);
                code_attribute_count += 1;
            }
            if options.debug_info && !method.local_vars.is_empty() {
                let name = pool.utf8("LocalVariableTable");
                let mut body = Vec::new();
                push_u2(&mut body, method.local_vars.len() as u16);
                for local in &method.local_vars {
                    let local_name = pool.utf8(&local.name);
                    let local_desc = pool.utf8(&local.descriptor);
                    push_u2(&mut body, local.start);
                    push_u2(&mut body, local.length);
                    push_u2(&mut body, local_name);
                    push_u2(&mut body, local_desc);
                    push_u2(&mut body, local.slot);
                }
                push_u2(&mut code_attributes, name);
                push_u4(&mut code_attributes, body.len() as u32);
                code_attributes.extend_from_slice(&body);
                code_attribute_count += 1;
            }
            if !method.frames.is_empty() {
                let name = pool.utf8("StackMapTable");
                let body = write_stack_map_table(pool, method);
                inner_builder.add_cp_since(program, pool, cp_scan);
                push_u2(&mut code_attributes, name);
                push_u4(&mut code_attributes, body.len() as u32);
                code_attributes.extend_from_slice(&body);
                code_attribute_count += 1;
            }
            let mut code_body = Vec::new();
            push_u2(&mut code_body, method.max_stack);
            push_u2(&mut code_body, method.max_locals);
            push_u4(&mut code_body, method.code.len() as u32);
            code_body.extend_from_slice(&method.code);
            push_u2(&mut code_body, method.exception_table.len() as u16);
            for &(start, end, handler, catch_type) in &method.exception_table {
                push_u2(&mut code_body, start);
                push_u2(&mut code_body, end);
                push_u2(&mut code_body, handler);
                push_u2(&mut code_body, catch_type);
            }
            push_u2(&mut code_body, code_attribute_count);
            code_body.extend_from_slice(&code_attributes);
            push_u2(&mut attributes, code_attribute_name);
            push_u4(&mut attributes, code_body.len() as u32);
            attributes.extend_from_slice(&code_body);
            attribute_count += 1;
        }
        if !method.throws.is_empty() {
            let name = pool.utf8("Exceptions");
            let mut body = Vec::new();
            push_u2(&mut body, method.throws.len() as u16);
            for thrown in &method.throws {
                let class_index = pool.class(thrown);
                inner_builder.add_name(program, thrown);
                push_u2(&mut body, class_index);
            }
            inner_builder.add_cp_since(program, pool, cp_scan);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, body.len() as u32);
            attributes.extend_from_slice(&body);
            attribute_count += 1;
        }
        if let Some(default) = &method.annotation_default {
            let mut names = Vec::new();
            collect_annotation_value_names(default, &mut names);
            for name in names {
                inner_builder.add_name(program, &name);
            }
            let name = pool.utf8("AnnotationDefault");
            let value = encode_annotation_value(pool, default);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, value.len() as u32);
            attributes.extend_from_slice(&value);
            attribute_count += 1;
        }
        let captured_tail = if method.name == "<init>" {
            program
                .class_by_internal(&class.internal_name)
                .map_or(0, |class| class.captured_vars.len())
        } else {
            0
        };
        let extra_len = method.param_synthetic.len().saturating_sub(captured_tail);
        let has_synthetic_param = method.param_synthetic[..extra_len]
            .iter()
            .any(|&value| value);
        if (options.parameters && !method.param_names.is_empty()) || has_synthetic_param {
            let name = pool.utf8("MethodParameters");
            let mut body = Vec::new();
            body.push(method.param_names.len() as u8);
            for (index, param) in method.param_names.iter().enumerate() {
                let synthetic = method.param_synthetic.get(index).copied().unwrap_or(false);
                if synthetic {
                    let stored = method
                        .param_synthetic_flags
                        .get(index)
                        .copied()
                        .unwrap_or(0);
                    push_u2(&mut body, 0);
                    push_u2(&mut body, if stored != 0 { stored } else { 0x8010 });
                } else if options.parameters {
                    let param_name = pool.utf8(param);
                    push_u2(&mut body, param_name);
                    push_u2(
                        &mut body,
                        method.param_flags.get(index).copied().unwrap_or(0),
                    );
                } else {
                    push_u2(&mut body, 0);
                    push_u2(
                        &mut body,
                        method.param_flags.get(index).copied().unwrap_or(0),
                    );
                }
            }
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, body.len() as u32);
            attributes.extend_from_slice(&body);
            attribute_count += 1;
        }
        if method.deprecated {
            let name = pool.utf8("Deprecated");
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, 0);
            attribute_count += 1;
        }
        if let Some(signature) = &method.signature {
            inner_builder.add_signature(program, signature);
            let name = pool.utf8("Signature");
            let signature_index = pool.utf8(signature);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, signature_index);
            attribute_count += 1;
        }
        add_annotation_inner_names(
            inner_builder,
            program,
            &method.annotations,
            &method.invisible_annotations,
        );
        annotation_attributes(
            pool,
            &mut attributes,
            &mut attribute_count,
            &method.annotations,
            &method.invisible_annotations,
        );
        for annotations in method
            .param_annotations
            .iter()
            .chain(method.param_invisible_annotations.iter())
        {
            let mut names = Vec::new();
            annotation_class_names(annotations, &mut names);
            for name in names {
                inner_builder.add_name(program, &name);
            }
        }
        write_parameter_annotations(
            pool,
            &mut attributes,
            &mut attribute_count,
            "RuntimeVisibleParameterAnnotations",
            &method.param_annotations,
        );
        write_parameter_annotations(
            pool,
            &mut attributes,
            &mut attribute_count,
            "RuntimeInvisibleParameterAnnotations",
            &method.param_invisible_annotations,
        );
        push_u2(&mut methods_bytes, method.flags);
        push_u2(&mut methods_bytes, name_index);
        push_u2(&mut methods_bytes, descriptor_index);
        push_u2(&mut methods_bytes, attribute_count);
        methods_bytes.extend_from_slice(&attributes);
    }
    methods_bytes
}
