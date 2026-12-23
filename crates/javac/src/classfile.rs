use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::CompileOptions;
use crate::codegen::{BootstrapMethod, CompiledMethod, MethodGen, StackMapFrame, VType};
use crate::model::{
    ACC_ABSTRACT, ACC_NATIVE, ACC_STATIC, AnnotationDecl, AnnotationValue, ClassDecl, ConstValue,
    JType, MethodDecl,
};
use crate::pool::{ConstantPool, CpEntry, push_u2, push_u4};
use crate::program::Program;

const STRING_CONCAT_DESCRIPTOR: &str = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";

pub(crate) fn compile_class(
    program: &Program,
    class: &ClassDecl,
    options: &CompileOptions,
) -> Vec<u8> {
    let mut pool = ConstantPool::new();
    let mut bootstraps: Vec<BootstrapMethod> = Vec::new();
    let mut compiled_methods: Vec<CompiledMethod> = Vec::new();
    let is_enum = class.flags & crate::model::ACC_ENUM != 0;
    if is_enum {
        // Match javac's constant pool creation order for lowered enum methods.
        let mut slots: Vec<Option<CompiledMethod>> = vec![None; class.methods.len()];
        let mut order: Vec<usize> = Vec::new();
        for wanted in [3u8, 1u8, 2u8] {
            if let Some(index) = class
                .methods
                .iter()
                .position(|m| m.enum_synthetic == wanted)
            {
                order.push(index);
            }
        }
        for (index, method) in class.methods.iter().enumerate() {
            if method.enum_synthetic == 0 {
                order.push(index);
            }
        }
        for index in order {
            slots[index] = Some(MethodGen::compile(
                program,
                class,
                &class.methods[index],
                &mut pool,
                &mut bootstraps,
            ));
        }
        for method in slots.into_iter().flatten() {
            compiled_methods.push(method);
        }
    } else {
        for method in &class.methods {
            compiled_methods.push(MethodGen::compile(
                program,
                class,
                method,
                &mut pool,
                &mut bootstraps,
            ));
        }
    }
    if !class.static_init.is_empty() || is_enum || class.has_assertions {
        let clinit = MethodDecl {
            name: "<clinit>".into(),
            flags: ACC_STATIC,
            return_ty: crate::model::JType::Void,
            params: Vec::new(),
            body: None,
            line: class.line,
            closing_line: class.line,
            is_constructor: false,
            synthetic_default: false,
            descriptor: "()V".into(),
            signature: None,
            throws: Vec::new(),
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
            deprecated: false,
            annotation_default: None,
            enum_synthetic: 0,
            bridge: None,
        };
        compiled_methods.push(MethodGen::compile(
            program,
            class,
            &clinit,
            &mut pool,
            &mut bootstraps,
        ));
    }

    // Header constants.
    let this_class = pool.class(&class.internal_name);
    let super_class = pool.class(&class.super_name);
    let interface_indices: Vec<u16> = class
        .interfaces
        .iter()
        .map(|interface| pool.class(interface))
        .collect();

    // Fields.
    let mut fields_bytes = Vec::new();
    push_u2(&mut fields_bytes, class.fields.len() as u16);
    for field in &class.fields {
        let name_index = pool.utf8(&field.name);
        let descriptor_index = pool.utf8(&field.ty.descriptor());
        let mut attributes = Vec::new();
        let mut attribute_count = 0u16;
        if let Some(constant) = &field.constant {
            let attribute_name = pool.utf8("ConstantValue");
            let value_index = match constant {
                ConstValue::Integer(value) => pool.integer(*value),
                ConstValue::Long(value) => pool.long(*value),
                ConstValue::Float(bits) => pool.float(*bits),
                ConstValue::Double(bits) => pool.double(*bits),
                ConstValue::String(value) => pool.string(value),
            };
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, value_index);
            attribute_count += 1;
        }
        if let Some(signature) = &field.signature {
            let attribute_name = pool.utf8("Signature");
            let signature_index = pool.utf8(signature);
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, signature_index);
            attribute_count += 1;
        }
        if field.deprecated {
            let attribute_name = pool.utf8("Deprecated");
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 0);
            attribute_count += 1;
        }
        annotation_attributes(
            &mut pool,
            &mut attributes,
            &mut attribute_count,
            &field.annotations,
            &field.invisible_annotations,
        );
        push_u2(&mut fields_bytes, field.flags);
        push_u2(&mut fields_bytes, name_index);
        push_u2(&mut fields_bytes, descriptor_index);
        push_u2(&mut fields_bytes, attribute_count);
        fields_bytes.extend_from_slice(&attributes);
    }

    // Methods.
    let mut methods_bytes = Vec::new();
    push_u2(&mut methods_bytes, compiled_methods.len() as u16);
    for method in &compiled_methods {
        let name_index = pool.utf8(&method.name);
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
                let body = write_stack_map_table(&mut pool, method);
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
                push_u2(&mut body, class_index);
            }
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, body.len() as u32);
            attributes.extend_from_slice(&body);
            attribute_count += 1;
        }
        if let Some(default) = &method.annotation_default {
            let name = pool.utf8("AnnotationDefault");
            let value = encode_annotation_value(&mut pool, default);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, value.len() as u32);
            attributes.extend_from_slice(&value);
            attribute_count += 1;
        }
        if method.deprecated {
            let name = pool.utf8("Deprecated");
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, 0);
            attribute_count += 1;
        }
        annotation_attributes(
            &mut pool,
            &mut attributes,
            &mut attribute_count,
            &method.annotations,
            &method.invisible_annotations,
        );
        let has_synthetic_param = method.param_synthetic.iter().any(|&value| value);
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
        if let Some(signature) = &method.signature {
            let name = pool.utf8("Signature");
            let signature_index = pool.utf8(signature);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, signature_index);
            attribute_count += 1;
        }
        push_u2(&mut methods_bytes, method.flags);
        push_u2(&mut methods_bytes, name_index);
        push_u2(&mut methods_bytes, descriptor_index);
        push_u2(&mut methods_bytes, attribute_count);
        methods_bytes.extend_from_slice(&attributes);
    }

    // Class attributes.
    let mut class_attributes = Vec::new();
    let mut class_attribute_count = 0u16;
    if let Some(signature) = &class.signature {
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
    annotation_attributes(
        &mut pool,
        &mut class_attributes,
        &mut class_attribute_count,
        &class.annotations,
        &class.invisible_annotations,
    );
    if let Some((enclosing_class, method_name, method_desc)) = &class.enclosing_method {
        let name = pool.utf8("EnclosingMethod");
        let class_index = pool.class(enclosing_class);
        let method_index = pool.name_and_type(method_name, method_desc);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 4);
        push_u2(&mut class_attributes, class_index);
        push_u2(&mut class_attributes, method_index);
        class_attribute_count += 1;
    }
    if let Some(host) = &class.nest_host {
        let name = pool.utf8("NestHost");
        let host_index = pool.class(host);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, host_index);
        class_attribute_count += 1;
    }
    if !class.nest_members.is_empty() {
        let name = pool.utf8("NestMembers");
        let member_indices: Vec<u16> = class
            .nest_members
            .iter()
            .map(|member| pool.class(member))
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
    let mut inner_entries: Vec<&ClassDecl> = Vec::new();
    let mut seen_inner: Vec<String> = Vec::new();
    if class.inner_name.is_some() {
        if let Some(super_class) = program.class_by_internal(&class.super_name) {
            if super_class.inner_name.is_some() {
                inner_entries.push(super_class);
                seen_inner.push(super_class.internal_name.clone());
            }
        }
        if let Some(outer_name) = &class.outer {
            if let Some(outer_class) = program.class_by_internal(outer_name) {
                if outer_class.inner_name.is_some()
                    && !seen_inner.contains(&outer_class.internal_name)
                {
                    inner_entries.push(outer_class);
                    seen_inner.push(outer_class.internal_name.clone());
                }
            }
        }
        inner_entries.push(class);
        seen_inner.push(class.internal_name.clone());
    }
    let mut referenced: Vec<&ClassDecl> = Vec::new();
    let mut referenced_names: Vec<String> = vec![class.super_name.clone()];
    referenced_names.extend(class.interfaces.iter().cloned());
    for field in &class.fields {
        if let Some(name) = field.ty.class_name() {
            referenced_names.push(name.to_string());
        } else if let JType::Array(_) = field.ty {
            let descriptor = field.ty.descriptor();
            if descriptor.starts_with("[L") && descriptor.ends_with(';') {
                referenced_names.push(descriptor[2..descriptor.len() - 1].to_string());
            }
        }
    }
    for method in &class.methods {
        if let Some(name) = method.return_ty.class_name() {
            referenced_names.push(name.to_string());
        }
        for param in &method.params {
            if let Some(name) = param.ty.class_name() {
                referenced_names.push(name.to_string());
            }
        }
        referenced_names.extend(method.throws.iter().cloned());
        if let Some(signature) = &method.signature {
            signature_class_names(signature, &mut referenced_names);
        }
    }
    for field in &class.fields {
        if let Some(signature) = &field.signature {
            signature_class_names(signature, &mut referenced_names);
        }
    }
    if let Some(signature) = &class.signature {
        signature_class_names(signature, &mut referenced_names);
    }
    annotation_class_names(&class.annotations, &mut referenced_names);
    annotation_class_names(&class.invisible_annotations, &mut referenced_names);
    for field in &class.fields {
        annotation_class_names(&field.annotations, &mut referenced_names);
        annotation_class_names(&field.invisible_annotations, &mut referenced_names);
    }
    for method in &class.methods {
        annotation_class_names(&method.annotations, &mut referenced_names);
        annotation_class_names(&method.invisible_annotations, &mut referenced_names);
    }
    for name in &referenced_names {
        if let Some(entry) = program.class_by_internal(name) {
            if entry.inner_name.is_some() {
                referenced.push(entry);
            }
        }
    }
    for pool_name in pool.class_names() {
        if let Some(entry) = program.class_by_internal(pool_name) {
            if entry.inner_name.is_some() {
                referenced.push(entry);
            }
        } else if pool_name.starts_with("[L") && pool_name.ends_with(';') {
            let inner = &pool_name[2..pool_name.len() - 1];
            if let Some(entry) = program.class_by_internal(inner) {
                if entry.inner_name.is_some() {
                    referenced.push(entry);
                }
            }
        }
    }
    if class.inner_name.is_some() {
        for entry in referenced {
            add_inner(entry, &mut inner_entries, &mut seen_inner);
        }
        let mut children: Vec<&ClassDecl> = program
            .classes
            .iter()
            .filter(|entry| {
                entry.inner_name.is_some()
                    && entry.outer.as_deref() == Some(class.internal_name.as_str())
            })
            .collect();
        children.reverse();
        for child in children {
            add_inner(child, &mut inner_entries, &mut seen_inner);
        }
    } else {
        for member in &class.nest_members {
            if let Some(child) = program.class_by_internal(member) {
                add_inner(child, &mut inner_entries, &mut seen_inner);
            }
        }
        for entry in referenced {
            add_inner(entry, &mut inner_entries, &mut seen_inner);
        }
    }
    if !inner_entries.is_empty() {
        let name = pool.utf8("InnerClasses");
        if class.inner_name.is_none() {
            inner_entries.sort_by_key(|entry| {
                pool.existing_class_index(&entry.internal_name)
                    .unwrap_or(u16::MAX)
            });
        }
        let entries: Vec<(u16, u16, u16, u16)> = inner_entries
            .iter()
            .map(|entry| {
                let inner = pool.class(&entry.internal_name);
                let outer = if entry.is_local {
                    0
                } else {
                    entry.outer.as_deref().map_or(0, |outer| pool.class(outer))
                };
                let inner_name = entry
                    .inner_name
                    .as_deref()
                    .map_or(0, |inner| pool.utf8(inner));
                (inner, outer, inner_name, entry.inner_flags)
            })
            .collect();
        let mut body = Vec::new();
        push_u2(&mut body, entries.len() as u16);
        for (inner, outer, inner_name, flags) in entries {
            push_u2(&mut body, inner);
            push_u2(&mut body, outer);
            push_u2(&mut body, inner_name);
            push_u2(&mut body, flags);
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
        let recipe_indices: Vec<u16> = bootstraps
            .iter()
            .map(|bootstrap| pool.string(&bootstrap.recipe))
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
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;

        let inner_name = pool.utf8("InnerClasses");
        let lookup_class = pool.class("java/lang/invoke/MethodHandles$Lookup");
        let method_handles_class = pool.class("java/lang/invoke/MethodHandles");
        let lookup_name = pool.utf8("Lookup");
        let mut body = Vec::new();
        push_u2(&mut body, 1);
        push_u2(&mut body, lookup_class);
        push_u2(&mut body, method_handles_class);
        push_u2(&mut body, lookup_name);
        push_u2(&mut body, 0x0019);
        push_u2(&mut class_attributes, inner_name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
    }

    let mut out = Vec::new();
    out.extend_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
    push_u2(&mut out, 0); // minor version
    push_u2(&mut out, options.major_version());
    pool.write(&mut out);
    push_u2(&mut out, class.flags);
    push_u2(&mut out, this_class);
    push_u2(&mut out, super_class);
    push_u2(&mut out, interface_indices.len() as u16);
    for index in interface_indices {
        push_u2(&mut out, index);
    }
    out.extend_from_slice(&fields_bytes);
    out.extend_from_slice(&methods_bytes);
    push_u2(&mut out, class_attribute_count);
    out.extend_from_slice(&class_attributes);
    out
}

fn annotation_attributes(
    pool: &mut ConstantPool,
    attributes: &mut Vec<u8>,
    attribute_count: &mut u16,
    visible: &[AnnotationDecl],
    invisible: &[AnnotationDecl],
) {
    for (name_text, annotations) in [
        ("RuntimeVisibleAnnotations", visible),
        ("RuntimeInvisibleAnnotations", invisible),
    ] {
        if annotations.is_empty() {
            continue;
        }
        let name = pool.utf8(name_text);
        let mut body = Vec::new();
        push_u2(&mut body, annotations.len() as u16);
        for annotation in annotations {
            write_annotation(pool, annotation, &mut body);
        }
        push_u2(attributes, name);
        push_u4(attributes, body.len() as u32);
        attributes.extend_from_slice(&body);
        *attribute_count += 1;
    }
}

fn write_annotation(pool: &mut ConstantPool, annotation: &AnnotationDecl, out: &mut Vec<u8>) {
    let type_index = pool.utf8(&annotation.descriptor);
    push_u2(out, type_index);
    push_u2(out, annotation.values.len() as u16);
    for (name, value) in &annotation.values {
        let name_index = pool.utf8(name);
        push_u2(out, name_index);
        out.extend_from_slice(&encode_annotation_value(pool, value));
    }
}

fn encode_annotation_value(pool: &mut ConstantPool, value: &AnnotationValue) -> Vec<u8> {
    let mut out = Vec::new();
    match value {
        AnnotationValue::Int(value) => {
            out.push(b'I');
            push_u2(&mut out, pool.integer(*value));
        }
        AnnotationValue::Long(value) => {
            out.push(b'J');
            push_u2(&mut out, pool.long(*value));
        }
        AnnotationValue::Float(bits) => {
            out.push(b'F');
            push_u2(&mut out, pool.float(*bits));
        }
        AnnotationValue::Double(bits) => {
            out.push(b'D');
            push_u2(&mut out, pool.double(*bits));
        }
        AnnotationValue::Char(value) => {
            out.push(b'C');
            push_u2(&mut out, pool.integer(i32::from(*value)));
        }
        AnnotationValue::Bool(value) => {
            out.push(b'Z');
            push_u2(&mut out, pool.integer(i32::from(*value)));
        }
        AnnotationValue::String(value) => {
            out.push(b's');
            push_u2(&mut out, pool.utf8(value));
        }
        AnnotationValue::Class(descriptor) => {
            out.push(b'c');
            push_u2(&mut out, pool.utf8(descriptor));
        }
        AnnotationValue::Enum(type_descriptor, constant) => {
            out.push(b'e');
            push_u2(&mut out, pool.utf8(type_descriptor));
            push_u2(&mut out, pool.utf8(constant));
        }
        AnnotationValue::Annotation(annotation) => {
            out.push(b'@');
            write_annotation(pool, annotation, &mut out);
        }
        AnnotationValue::Array(values) => {
            out.push(b'[');
            push_u2(&mut out, values.len() as u16);
            for item in values {
                out.extend_from_slice(&encode_annotation_value(pool, item));
            }
        }
    }
    out
}

fn annotation_class_names(annotations: &[AnnotationDecl], out: &mut Vec<String>) {
    for annotation in annotations {
        if annotation.descriptor.starts_with('L') {
            out.push(
                annotation
                    .descriptor
                    .trim_start_matches('L')
                    .trim_end_matches(';')
                    .to_string(),
            );
        }
        for (_, value) in &annotation.values {
            collect_annotation_value_names(value, out);
        }
    }
}

fn collect_annotation_value_names(value: &AnnotationValue, out: &mut Vec<String>) {
    match value {
        AnnotationValue::Class(descriptor) => {
            if let Some(name) = descriptor
                .strip_prefix('L')
                .and_then(|text| text.strip_suffix(';'))
            {
                out.push(name.to_string());
            }
        }
        AnnotationValue::Enum(descriptor, _) => {
            if let Some(name) = descriptor
                .strip_prefix('L')
                .and_then(|text| text.strip_suffix(';'))
            {
                out.push(name.to_string());
            }
        }
        AnnotationValue::Annotation(annotation) => {
            annotation_class_names(core::slice::from_ref(annotation), out);
        }
        AnnotationValue::Array(values) => {
            for item in values {
                collect_annotation_value_names(item, out);
            }
        }
        _ => {}
    }
}

fn signature_class_names(signature: &str, out: &mut Vec<String>) {
    let bytes = signature.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'L' {
            index += 1;
            let start = index;
            while index < bytes.len() && bytes[index] != b';' && bytes[index] != b'<' {
                index += 1;
            }
            if index > start {
                out.push(String::from_utf8_lossy(&bytes[start..index]).into_owned());
            }
            while index < bytes.len() && bytes[index] != b';' {
                index += 1;
            }
        }
        index += 1;
    }
}

fn add_inner<'a>(entry: &'a ClassDecl, entries: &mut Vec<&'a ClassDecl>, seen: &mut Vec<String>) {
    if entry.inner_name.is_some() && !seen.contains(&entry.internal_name) {
        seen.push(entry.internal_name.clone());
        entries.push(entry);
    }
}

fn write_stack_map_table(pool: &mut ConstantPool, method: &CompiledMethod) -> Vec<u8> {
    let mut out = Vec::new();
    push_u2(&mut out, method.frames.len() as u16);
    let mut previous_locals = method.initial_locals.clone();
    let mut previous_offset: i32 = -1;
    for frame in &method.frames {
        write_frame(
            pool,
            frame,
            &mut previous_locals,
            &mut previous_offset,
            &mut out,
        );
    }
    out
}

fn write_frame(
    pool: &mut ConstantPool,
    frame: &StackMapFrame,
    previous_locals: &mut Vec<VType>,
    previous_offset: &mut i32,
    out: &mut Vec<u8>,
) {
    let delta = i32::from(frame.offset) - *previous_offset - 1;
    let delta = u16::try_from(delta).unwrap_or(0);
    let same_locals = frame.locals == *previous_locals;
    let stack_empty = frame.stack.is_empty();
    if stack_empty && same_locals {
        if delta <= 63 {
            out.push(delta as u8);
        } else {
            out.push(251);
            push_u2(out, delta);
        }
    } else if frame.stack.len() == 1 && same_locals {
        let vti = encode_vti(pool, &frame.stack[0]);
        if delta <= 63 {
            out.push(64 + delta as u8);
            out.extend_from_slice(&vti);
        } else {
            out.push(247);
            push_u2(out, delta);
            out.extend_from_slice(&vti);
        }
    } else if stack_empty
        && frame.locals.len() < previous_locals.len()
        && previous_locals.len() - frame.locals.len() <= 3
        && previous_locals[..frame.locals.len()] == frame.locals[..]
    {
        let chopped = previous_locals.len() - frame.locals.len();
        out.push((251 - chopped) as u8);
        push_u2(out, delta);
    } else if stack_empty
        && frame.locals.len() > previous_locals.len()
        && frame.locals.len() - previous_locals.len() <= 3
        && frame.locals[..previous_locals.len()] == previous_locals[..]
    {
        let appended = frame.locals.len() - previous_locals.len();
        out.push((251 + appended) as u8);
        push_u2(out, delta);
        for ty in &frame.locals[previous_locals.len()..] {
            out.extend_from_slice(&encode_vti(pool, ty));
        }
    } else {
        out.push(255);
        push_u2(out, delta);
        push_u2(out, frame.locals.len() as u16);
        for ty in &frame.locals {
            out.extend_from_slice(&encode_vti(pool, ty));
        }
        push_u2(out, frame.stack.len() as u16);
        for ty in &frame.stack {
            out.extend_from_slice(&encode_vti(pool, ty));
        }
    }
    *previous_locals = frame.locals.clone();
    *previous_offset = i32::from(frame.offset);
}

fn encode_vti(pool: &mut ConstantPool, ty: &VType) -> Vec<u8> {
    match ty {
        VType::Top => vec![0],
        VType::Int => vec![1],
        VType::Float => vec![2],
        VType::Double => vec![3],
        VType::Long => vec![4],
        VType::Null => vec![5],
        VType::Object(name) => {
            let index = pool.class(name);
            let mut out = vec![7];
            push_u2(&mut out, index);
            out
        }
    }
}

#[allow(dead_code)]
fn _cp_check(_: &CpEntry) {}
