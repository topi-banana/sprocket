use super::*;

pub(crate) fn write_fields(
    program: &Program,
    class: &ClassDecl,
    pool: &mut ConstantPool,
    inner_builder: &mut InnerBuilder,
) -> Vec<u8> {
    let mut fields_bytes = Vec::new();
    push_u2(&mut fields_bytes, class.fields.len() as u16);
    for field in &class.fields {
        let name_index = pool.utf8(&field.name);
        let descriptor = field.ty.descriptor();
        inner_builder.add_descriptor(program, &descriptor);
        let descriptor_index = pool.utf8(&descriptor);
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
        if field.deprecated {
            let attribute_name = pool.utf8("Deprecated");
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 0);
            attribute_count += 1;
        }
        if let Some(signature) = &field.signature {
            inner_builder.add_signature(program, signature);
            let attribute_name = pool.utf8("Signature");
            let signature_index = pool.utf8(signature);
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, signature_index);
            attribute_count += 1;
        }
        add_annotation_inner_names(
            inner_builder,
            program,
            &field.annotations,
            &field.invisible_annotations,
        );
        annotation_attributes(
            pool,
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
    fields_bytes
}
