use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_class(
    node: &SyntaxNode,
    name: String,
    internal_name: String,
    flags: u16,
    super_name: String,
    interfaces: Vec<String>,
    class_signature: Option<String>,
    line: u32,
    annotations: Vec<AnnotationDecl>,
    invisible_annotations: Vec<AnnotationDecl>,
    deprecated: bool,
    outer_class: Option<String>,
    outer_field: Option<String>,
    inner_name: Option<String>,
    inner_flags: u16,
    nest_host: Option<String>,
    is_local: bool,
    enclosing_method: Option<(String, String, String)>,
    has_explicit_constructor: bool,
    mut fields: Vec<FieldDecl>,
    mut methods: Vec<MethodDecl>,
    static_init: Vec<InitItem>,
    instance_init: Vec<InitItem>,
    ctx: &ExtractContext<'_>,
    source_file: &str,
    is_nested: bool,
) -> ClassDecl {
    if !has_explicit_constructor {
        let visibility = if is_nested {
            inner_flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED)
        } else {
            flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED)
        };
        let ctor_closing_line = if instance_init.is_empty() || outer_field.is_some() {
            line
        } else {
            instance_init
                .iter()
                .chain(static_init.iter())
                .filter_map(|item| match item {
                    InitItem::Field { line, .. } => Some(*line),
                    InitItem::Block(_) => None,
                })
                .max()
                .unwrap_or(0)
        };
        methods.insert(
            0,
            MethodDecl {
                name: "<init>".into(),
                flags: visibility,
                return_ty: JType::Void,
                params: Vec::new(),
                body: Some(Block {
                    statements: Vec::new(),
                    line,
                    closing_line: ctor_closing_line,
                }),
                line,
                closing_line: ctor_closing_line,
                is_constructor: true,
                synthetic_default: true,
                descriptor: "()V".into(),
                signature: None,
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
    let has_assertions = methods
        .iter()
        .filter_map(|method| method.body.as_ref())
        .any(block_has_assert)
        || static_init.iter().any(|item| match item {
            InitItem::Block(block) => block_has_assert(block),
            InitItem::Field { expr, .. } => expr_has_assert(expr),
        })
        || instance_init.iter().any(|item| match item {
            InitItem::Block(block) => block_has_assert(block),
            InitItem::Field { expr, .. } => expr_has_assert(expr),
        });
    if has_assertions && flags & ACC_INTERFACE == 0 {
        fields.push(FieldDecl {
            name: "$assertionsDisabled".into(),
            ty: JType::Boolean,
            flags: ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
            constant: None,
            constant_init: None,
            signature: None,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
            deprecated: false,
        });
    }
    if let Some(outer_internal) = &outer_class {
        if outer_field.is_some() {
            let outer_ty = JType::Object(outer_internal.clone());
            for method in methods.iter_mut().filter(|method| method.is_constructor) {
                let outer_param_flags = if inner_flags & ACC_PRIVATE != 0 {
                    0x1010
                } else {
                    0x8010
                };
                method.params.insert(
                    0,
                    Param {
                        name: String::new(),
                        ty: outer_ty.clone(),
                        synthetic: true,
                        synthetic_flags: outer_param_flags,
                        param_flags: 0,
                        annotations: Vec::new(),
                        invisible_annotations: Vec::new(),
                    },
                );
                method.descriptor = make_descriptor(&method.params, &JType::Void);
            }
            fields.push(FieldDecl {
                name: outer_field.clone().unwrap_or_else(|| "this$0".into()),
                ty: outer_ty,
                flags: ACC_FINAL | ACC_SYNTHETIC,
                constant: None,
                constant_init: None,
                signature: None,
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
            });
        }
    }
    ClassDecl {
        name,

        internal_name,

        flags,

        super_name,

        interfaces,

        fields,

        methods,

        static_init,

        instance_init,

        line,

        start_line: declaration_start_line(node, line, ctx),

        source_file: source_file.to_string(),

        package: ctx.resolver.package.clone(),

        imports: ctx.resolver.imports.clone(),

        wildcard_imports: ctx.resolver.wildcard_imports.clone(),

        declared: ctx.resolver.declared.clone(),

        static_imports: ctx.resolver.static_imports.clone(),

        static_wildcard_imports: ctx.resolver.static_wildcard_imports.clone(),

        signature: class_signature,

        is_sealed: false,

        permitted_subclasses: Vec::new(),

        annotations,

        invisible_annotations,

        deprecated,

        outer: outer_class,

        needs_outer_field: outer_field.is_some(),

        outer_field,

        inner_name,

        inner_flags,

        nest_host,

        nest_members: Vec::new(),

        enum_constants: Vec::new(),

        has_assertions,

        assertions_disabled_owner: None,

        assertions_status_class: None,

        is_local,

        enclosing_method,

        enum_switch_maps: Vec::new(),

        captured_vars: Vec::new(),

        local_constants: BTreeMap::new(),
    }
}
