use super::*;

pub(crate) fn write_parameter_annotations(
    pool: &mut ConstantPool,
    attributes: &mut Vec<u8>,
    attribute_count: &mut u16,
    attribute_name: &str,
    params: &[Vec<AnnotationDecl>],
) {
    if !params.iter().any(|annotations| !annotations.is_empty()) {
        return;
    }
    let name = pool.utf8(attribute_name);
    let mut body = Vec::new();
    body.push(params.len() as u8);
    for param in params {
        push_u2(&mut body, param.len() as u16);
        for annotation in param {
            write_annotation(pool, annotation, &mut body);
        }
    }
    push_u2(attributes, name);
    push_u4(attributes, body.len() as u32);
    attributes.extend_from_slice(&body);
    *attribute_count += 1;
}

pub(crate) fn add_annotation_inner_names(
    inner_builder: &mut InnerBuilder,
    program: &Program,
    visible: &[AnnotationDecl],
    invisible: &[AnnotationDecl],
) {
    let mut names = Vec::new();
    annotation_class_names(visible, &mut names);
    annotation_class_names(invisible, &mut names);
    for name in names {
        inner_builder.add_name(program, &name);
    }
}

pub(crate) fn annotation_attributes(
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

pub(crate) fn write_annotation(
    pool: &mut ConstantPool,
    annotation: &AnnotationDecl,
    out: &mut Vec<u8>,
) {
    let type_index = pool.utf8(&annotation.descriptor);
    push_u2(out, type_index);
    push_u2(out, annotation.values.len() as u16);
    for (name, value) in &annotation.values {
        let name_index = pool.utf8(name);
        push_u2(out, name_index);
        out.extend_from_slice(&encode_annotation_value(pool, value));
    }
}

pub(crate) fn encode_annotation_value(pool: &mut ConstantPool, value: &AnnotationValue) -> Vec<u8> {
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

pub(crate) fn annotation_class_names(annotations: &[AnnotationDecl], out: &mut Vec<String>) {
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

pub(crate) fn collect_annotation_value_names(value: &AnnotationValue, out: &mut Vec<String>) {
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
