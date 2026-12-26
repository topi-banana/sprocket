use super::*;

pub(crate) fn extract_enum(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    outer: Option<&NestedOuter>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> Option<ClassDecl> {
    let declared_flags = parse_modifiers(node);
    let mut flags = declared_flags | ACC_ENUM | ACC_SUPER | ACC_FINAL;
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    let current_depth = outer.map_or(0, |parent| parent.depth + 1);
    let internal_name = outer.map_or_else(
        || format!("{prefix}{name}"),
        |parent| {
            if parent.local {
                format!("{}${}{}", parent.internal, parent.local_index, name)
            } else {
                format!("{}${name}", parent.internal)
            }
        },
    );
    let (outer_class, inner_name, inner_flags) = if let Some(parent) = outer {
        let mut inner_flags = declared_flags | ACC_STATIC | ACC_FINAL | ACC_ENUM;
        if parent.parent_is_interface {
            inner_flags |= ACC_PUBLIC;
        }
        let mut class_flags = flags & !(ACC_STATIC | ACC_PRIVATE | ACC_PROTECTED);
        if declared_flags & ACC_PROTECTED != 0 || parent.parent_is_interface {
            class_flags |= ACC_PUBLIC;
        }
        flags = class_flags;
        (
            Some(parent.internal.clone()),
            Some(name.clone()),
            inner_flags,
        )
    } else {
        (None, None, 0)
    };
    let nest_host = outer.map(|parent| parent.nest_root.clone());
    let mut interfaces = Vec::new();
    let mut interface_nodes = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ImplementsClause)
        && let Some(list) = clause.child_node(SyntaxKind::TypeList)
    {
        for ty in list.children_nodes(SyntaxKind::TypeRef) {
            if let JType::Object(name) = type_from_ref(&ty, ctx) {
                interfaces.push(name);
            }
            interface_nodes.push(ty);
        }
    }
    ctx.type_supers.insert(
        internal_name.clone(),
        ("java/lang/Enum".into(), interfaces.clone()),
    );
    let line = node.child_token(SyntaxKind::KwEnum).map_or_else(
        || ctx.lines.line(node.range().start()),
        |token| ctx.lines.line(token.range().start()),
    );
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    if outer.is_some() {
        ctx.type_var_names.clear();
        ctx.type_var_erasures.clear();
    }
    let (annotations, invisible_annotations, deprecated) = extract_annotations(node, ctx);
    let mut class_signature = format!("Ljava/lang/Enum<L{internal_name};>;");
    for ty in &interface_nodes {
        class_signature.push_str(&type_signature(ty, ctx));
    }
    let enum_type = JType::Object(internal_name.clone());
    let enum_array = JType::Array(Box::new(enum_type.clone()));
    let body = node.child_node(SyntaxKind::EnumBody)?;
    let previous_depth = ctx.current_depth;
    ctx.current_depth = current_depth;
    let previous_this_level = ctx.current_this_level;
    ctx.current_this_level = 0;
    let (enum_constants, mut fields) = extract_enum_constants(&body, &enum_type, ctx);
    let (methods, static_init, instance_init, has_explicit_constructor) = extract_enum_members(
        &body,
        package,
        source_file,
        &internal_name,
        current_depth,
        &ctx.current_nest_root.clone(),
        &mut fields,
        ctx,
        nested_classes,
    );
    let all_methods = build_enum_methods(
        &enum_type,
        &enum_array,
        line,
        methods,
        &mut fields,
        has_explicit_constructor,
        &instance_init,
    );
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    ctx.current_depth = previous_depth;
    ctx.current_this_level = previous_this_level;
    Some(ClassDecl {
        name,
        internal_name,
        flags,
        super_name: "java/lang/Enum".into(),
        interfaces,
        fields,
        methods: all_methods,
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
        signature: Some(class_signature),
        is_sealed: false,
        permitted_subclasses: Vec::new(),
        annotations,
        invisible_annotations,
        deprecated,
        outer: outer_class,
        outer_field: None,
        needs_outer_field: false,
        inner_name,
        inner_flags,
        nest_host,
        nest_members: Vec::new(),
        enum_constants,
        has_assertions: false,
        assertions_disabled_owner: None,
        assertions_status_class: None,
        is_local: outer.is_some_and(|parent| parent.local),
        enclosing_method: outer.and_then(|parent| {
            if parent.local {
                parent
                    .enclosing_method
                    .as_ref()
                    .map(|(method, desc)| (parent.internal.clone(), method.clone(), desc.clone()))
            } else {
                None
            }
        }),
        enum_switch_maps: Vec::new(),
        captured_vars: Vec::new(),
        local_constants: BTreeMap::new(),
    })
}
