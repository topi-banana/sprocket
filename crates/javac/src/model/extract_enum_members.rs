use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn extract_enum_members(
    body: &SyntaxNode,
    package: &str,
    source_file: &str,
    internal_name: &str,
    current_depth: u32,
    nest_root: &str,
    fields: &mut Vec<FieldDecl>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> (Vec<MethodDecl>, Vec<InitItem>, Vec<InitItem>, bool) {
    let mut methods = Vec::new();
    let mut static_init = Vec::new();
    let mut instance_init = Vec::new();
    let mut has_explicit_constructor = false;
    for member in body.children_nodes(SyntaxKind::Member) {
        let Some(member_node) = member.first_child_node() else {
            continue;
        };
        match member_node.kind() {
            SyntaxKind::FieldDecl => {
                extract_field(
                    member_node,
                    fields,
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
                if let Some(mut method) = extract_constructor(member_node, ctx) {
                    method.flags = (method.flags | ACC_PRIVATE) & !(ACC_PUBLIC | ACC_PROTECTED);
                    methods.push(method);
                }
            }
            SyntaxKind::InitializerBlock => {
                let is_static = member_node.child_token(SyntaxKind::KwStatic).is_some();
                if let Some(block_node) = member_node.child_node(SyntaxKind::Block)
                    && let Some(block) = extract_block(&block_node, ctx)
                {
                    if is_static {
                        static_init.push(InitItem::Block(block));
                    } else {
                        instance_init.push(InitItem::Block(block));
                    }
                }
            }
            SyntaxKind::TypeDecl => {
                if let Some(nested_node) = member_node.first_child_node() {
                    let child_outer = NestedOuter {
                        internal: internal_name.to_string(),
                        depth: current_depth,
                        this_level: 0,
                        nest_root: nest_root.to_string(),
                        parent_is_interface: false,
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
                                    .any(|value| value.as_str() == internal_name)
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
                                    .any(|value| value.as_str() == internal_name)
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
    (
        methods,
        static_init,
        instance_init,
        has_explicit_constructor,
    )
}
