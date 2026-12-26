use super::*;

pub(crate) fn compile_class(
    program: &Program,
    class: &ClassDecl,
    options: &CompileOptions,
) -> Vec<u8> {
    let mut pool = ConstantPool::new();
    let mut bootstraps: Vec<BootstrapMethod> = Vec::new();
    let constant_refs = crate::codegen::collect_constant_refs(program, class);
    for name in constant_refs.iter().rev() {
        pool.class(name);
    }
    let compiled_methods = compile_methods(program, class, &mut pool, &mut bootstraps);

    // Header constants.
    let this_class = pool.class(&class.internal_name);
    let super_class = pool.class(&class.super_name);
    let interface_indices: Vec<u16> = class
        .interfaces
        .iter()
        .map(|interface| pool.class(interface))
        .collect();

    let mut inner_builder = InnerBuilder::new();
    let mut cp_scan = 0usize;
    inner_builder.add_cp_since(program, &pool, &mut cp_scan);
    inner_builder.add_class_children(program, class);
    let fields_bytes = write_fields(program, class, &mut pool, &mut inner_builder);
    let methods_bytes = write_methods(
        program,
        class,
        options,
        &compiled_methods,
        &mut pool,
        &mut inner_builder,
        &mut cp_scan,
    );
    let (class_attributes, class_attribute_count) = write_class_attributes(
        program,
        class,
        &bootstraps,
        &mut pool,
        &mut inner_builder,
        &mut cp_scan,
    );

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
