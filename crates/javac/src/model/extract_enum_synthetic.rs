use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_enum_methods(
    enum_type: &JType,
    enum_array: &JType,
    line: u32,
    mut methods: Vec<MethodDecl>,
    fields: &mut Vec<FieldDecl>,
    has_explicit_constructor: bool,
    instance_init: &[InitItem],
) -> Vec<MethodDecl> {
    let synth_param = |ty: JType, flags: u16| Param {
        name: String::new(),
        ty,
        synthetic: true,
        synthetic_flags: flags,
        param_flags: 0,
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
    };
    let string_ty = JType::Object("java/lang/String".into());
    for method in methods.iter_mut().filter(|method| method.is_constructor) {
        if method.signature.is_none() {
            method.signature = Some(method.descriptor.clone());
        }
        method.params.insert(0, synth_param(JType::Int, 0x1000));
        method
            .params
            .insert(0, synth_param(string_ty.clone(), 0x1000));
        method.descriptor = make_descriptor(&method.params, &JType::Void);
    }
    if !has_explicit_constructor {
        let ctor_closing_line = if instance_init.is_empty() {
            line
        } else {
            instance_init
                .iter()
                .filter_map(|item| match item {
                    InitItem::Field { line, .. } => Some(*line),
                    InitItem::Block(_) => None,
                })
                .max()
                .unwrap_or(line)
        };
        let params = vec![
            synth_param(string_ty.clone(), 0x1000),
            synth_param(JType::Int, 0x1000),
        ];
        let descriptor = make_descriptor(&params, &JType::Void);
        methods.insert(
            0,
            MethodDecl {
                name: "<init>".into(),
                flags: ACC_PRIVATE,
                return_ty: JType::Void,
                params,
                body: Some(Block {
                    statements: Vec::new(),
                    line,
                    closing_line: ctor_closing_line,
                }),
                line,
                closing_line: ctor_closing_line,
                is_constructor: true,
                synthetic_default: true,
                descriptor,
                signature: Some("()V".into()),
                throws: Vec::new(),
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
                annotation_default: None,
                enum_synthetic: 0,
                bridge: None,
                accessor: None,
            },
        );
    }
    let values_descriptor = format!("(){}", enum_array.descriptor());
    let valueof_descriptor = format!("(Ljava/lang/String;){}", enum_type.descriptor());
    let synthetic_method = |method_name: &str,
                            method_flags: u16,
                            return_ty: JType,
                            params: Vec<Param>,
                            descriptor: String,
                            kind: u8| MethodDecl {
        name: method_name.into(),
        flags: method_flags,
        return_ty,
        params,
        body: None,
        line,
        closing_line: line,
        is_constructor: false,
        synthetic_default: false,
        descriptor,
        signature: None,
        throws: Vec::new(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: kind,
        bridge: None,
        accessor: None,
    };
    let mut all_methods = Vec::new();
    all_methods.push(synthetic_method(
        "values",
        ACC_PUBLIC | ACC_STATIC,
        enum_array.clone(),
        Vec::new(),
        values_descriptor.clone(),
        1,
    ));
    all_methods.push(synthetic_method(
        "valueOf",
        ACC_PUBLIC | ACC_STATIC,
        enum_type.clone(),
        vec![Param {
            name: String::new(),
            ty: string_ty.clone(),
            synthetic: true,
            synthetic_flags: 0x8000,
            param_flags: 0,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
        }],
        valueof_descriptor,
        2,
    ));
    all_methods.extend(methods);
    all_methods.push(synthetic_method(
        "$values",
        ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC,
        enum_array.clone(),
        Vec::new(),
        values_descriptor,
        3,
    ));
    let mut values_field_name = "$VALUES".to_string();
    while fields.iter().any(|field| field.name == values_field_name) {
        values_field_name.push('$');
    }
    fields.push(FieldDecl {
        name: values_field_name,
        ty: enum_array.clone(),
        flags: ACC_PRIVATE | ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
        constant: None,
        constant_init: None,
        signature: None,
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
    });
    all_methods
}
