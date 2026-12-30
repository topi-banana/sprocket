use super::*;

pub(crate) fn extract_local_type_decl(
    concrete: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Option<Stmt> {
    let class_node = concrete.first_child_node()?;
    let local_name = class_node
        .child_token(SyntaxKind::Ident)
        .map_or_else(String::new, |token| token.text().to_string());
    let local_index = {
        let count = ctx
            .local_class_counts
            .entry(local_name.clone())
            .or_insert(0);
        *count += 1;
        *count
    };
    let enclosing = ctx.current_method.clone();
    let parent = NestedOuter {
        internal: ctx.current_class.clone(),
        depth: ctx.current_depth,
        this_level: ctx.current_this_level,
        nest_root: ctx.current_nest_root.clone(),
        parent_is_interface: false,
        local: true,
        local_index,
        enclosing_method: Some(
            enclosing
                .as_ref()
                .map(|(method, desc, _)| (method.clone(), desc.clone()))
                .unwrap_or_else(|| (String::new(), String::new())),
        ),
        enclosing_static: enclosing
            .as_ref()
            .is_some_and(|(_, _, is_static)| *is_static),
        no_outer_this: ctx.in_ctor_prologue
            && enclosing
                .as_ref()
                .is_some_and(|(method, _, is_static)| method == "<init>" && !*is_static),
    };
    let local_internal = format!("{}${}{}", ctx.current_class, local_index, local_name);
    ctx.local_types.insert(local_name.clone(), local_internal);
    let package = ctx.resolver.package.clone();
    let source_file = ctx
        .source_name
        .rsplit('/')
        .next()
        .unwrap_or(ctx.source_name)
        .to_string();
    let mut local_nested = Vec::new();
    let extracted = match class_node.kind() {
        SyntaxKind::ClassDecl => extract_class(
            class_node,
            &package,
            &source_file,
            Some(&parent),
            ctx,
            &mut local_nested,
        ),
        SyntaxKind::EnumDecl => extract_enum(
            class_node,
            &package,
            &source_file,
            Some(&parent),
            ctx,
            &mut local_nested,
        ),
        SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl => extract_interface(
            class_node,
            &package,
            &source_file,
            class_node.kind() == SyntaxKind::AnnotationTypeDecl,
            Some(&parent),
            ctx,
            &mut local_nested,
        ),
        _ => {
            ctx.error(class_node, "local records are not supported");
            None
        }
    };
    if let Some(local_class) = extracted {
        ctx.local_classes.push(local_class);
        ctx.local_classes.extend(local_nested);
    }
    Some(Stmt::Empty(0))
}
