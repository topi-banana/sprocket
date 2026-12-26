use super::*;

pub(crate) fn extract_interface(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    is_annotation: bool,
    outer: Option<&NestedOuter>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> Option<ClassDecl> {
    let declared_flags = parse_modifiers(node);
    let mut flags = declared_flags | ACC_INTERFACE | ACC_ABSTRACT;
    if is_annotation {
        flags |= ACC_ANNOTATION;
    }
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
        let mut inner_flags = declared_flags | ACC_STATIC | ACC_INTERFACE | ACC_ABSTRACT;
        if is_annotation {
            inner_flags |= ACC_ANNOTATION;
        }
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
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    if outer.is_some() {
        ctx.type_var_names.clear();
        ctx.type_var_erasures.clear();
    }
    let type_params_sig = enter_type_params(node, ctx);
    let mut interfaces = Vec::new();
    let mut interface_nodes = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ExtendsClause) {
        for ty in clause.children_nodes(SyntaxKind::TypeRef) {
            if let JType::Object(name) = type_from_ref(&ty, ctx) {
                interfaces.push(name);
            }
            interface_nodes.push(ty);
        }
    }
    if is_annotation {
        interfaces.push("java/lang/annotation/Annotation".into());
    }
    ctx.type_supers.insert(
        internal_name.clone(),
        ("java/lang/Object".into(), interfaces.clone()),
    );
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let mut class_signature = None;
    if type_params_sig.is_some()
        || interface_nodes
            .iter()
            .any(|ty| type_ref_has_generics(ty, ctx))
    {
        let mut sig = type_params_sig.clone().unwrap_or_default();
        sig.push_str("Ljava/lang/Object;");
        for ty in &interface_nodes {
            sig.push_str(&type_signature(ty, ctx));
        }
        class_signature = Some(sig);
    }
    let line = ctx.lines.line(node.range().start());
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut static_init = Vec::new();
    let mut instance_init = Vec::new();
    let body = node.child_node(SyntaxKind::ClassBody)?;
    let previous_depth = ctx.current_depth;
    ctx.current_depth = current_depth;
    let previous_this_level = ctx.current_this_level;
    ctx.current_this_level = 0;
    for member in body.children_nodes(SyntaxKind::Member) {
        let Some(member_node) = member.first_child_node() else {
            continue;
        };
        match member_node.kind() {
            SyntaxKind::FieldDecl => {
                extract_field(
                    member_node,
                    &mut fields,
                    &mut static_init,
                    &mut instance_init,
                    ctx,
                    true,
                );
            }
            SyntaxKind::MethodDecl => {
                if let Some(mut method) = extract_method(member_node, ctx) {
                    if method.body.is_some() {
                        if method.flags & ACC_PRIVATE == 0 {
                            method.flags |= ACC_PUBLIC;
                        }
                        method.flags &= !ACC_ABSTRACT;
                    } else {
                        method.flags |= ACC_PUBLIC | ACC_ABSTRACT;
                    }
                    methods.push(method);
                }
            }
            SyntaxKind::InitializerBlock => {}
            SyntaxKind::TypeDecl => {
                if let Some(nested_node) = member_node.first_child_node() {
                    let child_outer = NestedOuter {
                        internal: internal_name.clone(),
                        depth: current_depth,
                        this_level: 0,
                        nest_root: outer.map_or_else(
                            || internal_name.clone(),
                            |parent| parent.nest_root.clone(),
                        ),
                        parent_is_interface: true,
                        local: false,
                        local_index: 0,
                        enclosing_method: None,
                        enclosing_static: false,
                        no_outer_this: false,
                    };
                    if ctx
                        .local_types
                        .values()
                        .any(|value| value == &internal_name)
                        && let Some(ident) = nested_node.child_token(SyntaxKind::Ident)
                    {
                        ctx.local_types.insert(
                            ident.text().to_string(),
                            format!("{internal_name}${}", ident.text()),
                        );
                    }
                    match nested_node.kind() {
                        SyntaxKind::ClassDecl => {
                            if let Some(child) = extract_class(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                if ctx
                                    .local_types
                                    .values()
                                    .any(|value| value == &internal_name)
                                {
                                    ctx.local_types
                                        .insert(child.name.clone(), child.internal_name.clone());
                                }
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl => {
                            if let Some(child) = extract_interface(
                                nested_node,
                                package,
                                source_file,
                                nested_node.kind() == SyntaxKind::AnnotationTypeDecl,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                if ctx
                                    .local_types
                                    .values()
                                    .any(|value| value == &internal_name)
                                {
                                    ctx.local_types
                                        .insert(child.name.clone(), child.internal_name.clone());
                                }
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::EnumDecl => {
                            if let Some(child) = extract_enum(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                if ctx
                                    .local_types
                                    .values()
                                    .any(|value| value == &internal_name)
                                {
                                    ctx.local_types
                                        .insert(child.name.clone(), child.internal_name.clone());
                                }
                                nested_classes.push(child);
                            }
                        }
                        _ => ctx.error(member_node, "unsupported nested type declaration"),
                    }
                }
            }
            SyntaxKind::EmptyDecl => {}
            _ => {}
        }
    }
    let has_assertions = methods
        .iter()
        .filter_map(|method| method.body.as_ref())
        .any(block_has_assert);
    let is_sealed = parse_sealed_modifier(node);
    let permitted_subclasses = extract_permitted_subclasses(node, ctx);
    ctx.current_depth = previous_depth;
    ctx.current_this_level = previous_this_level;
    let result = Some(ClassDecl {
        name,
        internal_name,
        flags,
        super_name: "java/lang/Object".into(),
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
        is_sealed,
        permitted_subclasses,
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
        enum_constants: Vec::new(),
        has_assertions,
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
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    result
}
