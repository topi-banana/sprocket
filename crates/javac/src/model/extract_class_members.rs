use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn extract_class_members(
    body: &SyntaxNode,
    package: &str,
    source_file: &str,
    internal_name: &str,
    flags: u16,
    current_depth: u32,
    this_level: u32,
    nest_root: &str,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> (
    Vec<FieldDecl>,
    Vec<MethodDecl>,
    Vec<InitItem>,
    Vec<InitItem>,
    bool,
) {
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut static_init = Vec::new();
    let mut instance_init = Vec::new();
    let mut has_explicit_constructor = false;
    if ctx
        .local_types
        .values()
        .any(|value| value.as_str() == internal_name)
    {
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(member_node) = member.first_child_node() else {
                continue;
            };
            if member_node.kind() != SyntaxKind::TypeDecl {
                continue;
            }
            let Some(nested_node) = member_node.first_child_node() else {
                continue;
            };
            if let Some(ident) = nested_node.child_token(SyntaxKind::Ident) {
                ctx.local_types
                    .entry(ident.text().to_string())
                    .or_insert_with(|| format!("{internal_name}${}", ident.text()));
            }
        }
    }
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
                    false,
                );
            }
            SyntaxKind::MethodDecl => {
                if let Some(method) = extract_method(member_node, ctx) {
                    methods.push(method);
                }
            }
            SyntaxKind::ConstructorDecl => {
                has_explicit_constructor = true;
                if let Some(method) = extract_constructor(member_node, ctx) {
                    methods.push(method);
                }
            }
            SyntaxKind::InitializerBlock => {
                let is_static = member_node.child_token(SyntaxKind::KwStatic).is_some();
                if let Some(block_node) = member_node.child_node(SyntaxKind::Block) {
                    if let Some(block) = extract_block(&block_node, ctx) {
                        if is_static {
                            static_init.push(InitItem::Block(block));
                        } else {
                            instance_init.push(InitItem::Block(block));
                        }
                    }
                }
            }
            SyntaxKind::TypeDecl => {
                if let Some(nested_node) = member_node.first_child_node() {
                    let child_outer = NestedOuter {
                        internal: internal_name.to_string(),
                        depth: current_depth,
                        this_level,
                        nest_root: nest_root.to_string(),
                        parent_is_interface: flags & (ACC_INTERFACE | ACC_ANNOTATION) != 0,
                        local: false,
                        local_index: 0,
                        enclosing_method: None,
                        enclosing_static: false,
                        no_outer_this: false,
                    };
                    if ctx
                        .local_types
                        .values()
                        .any(|value| value.as_str() == internal_name)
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
                                    .any(|value| value.as_str() == internal_name)
                                {
                                    ctx.local_types.insert(
                                        child.name.clone(),
                                        child.internal_name.to_string(),
                                    );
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
                                    .any(|value| value.as_str() == internal_name)
                                {
                                    ctx.local_types.insert(
                                        child.name.clone(),
                                        child.internal_name.to_string(),
                                    );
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
                                    .any(|value| value.as_str() == internal_name)
                                {
                                    ctx.local_types.insert(
                                        child.name.clone(),
                                        child.internal_name.to_string(),
                                    );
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
    (
        fields,
        methods,
        static_init,
        instance_init,
        has_explicit_constructor,
    )
}
