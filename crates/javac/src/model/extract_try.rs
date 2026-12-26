use super::*;

pub(crate) fn extract_try_statement(
    concrete: &SyntaxNode,
    line: u32,
    ctx: &mut ExtractContext<'_>,
) -> Option<Stmt> {
    let mut resources = Vec::new();
    if let Some(list) = concrete.child_node(SyntaxKind::ResourceList) {
        for resource in list.children_nodes(SyntaxKind::Resource) {
            let Some(inner) = resource.first_child_node() else {
                continue;
            };
            if inner.kind() == SyntaxKind::LocalVarDeclNoSemi {
                let ty = inner
                    .child_node(SyntaxKind::TypeRef)
                    .map(|ty| type_from_ref(&ty, ctx));
                let (name, init, dims, line) = inner
                    .child_node(SyntaxKind::VarDeclList)
                    .and_then(|decls| {
                        decls
                            .children_nodes(SyntaxKind::VarDeclarator)
                            .into_iter()
                            .next()
                    })
                    .map_or((None, None, 0, line), |decl| {
                        let name = decl
                            .child_token(SyntaxKind::Ident)
                            .map(|t| t.text().to_string());
                        let dims = trailing_array_dims(&decl);
                        let init = decl
                            .child_node(SyntaxKind::Expr)
                            .and_then(|e| extract_expr(&e, ctx));
                        (name, init, dims, ctx.lines.line(decl.range().start()))
                    });
                resources.push(ResourceDecl {
                    ty: ty.map(|ty| wrap_array(ty, dims)),
                    name,
                    init,
                    line,
                });
            } else if let Some(expr) = extract_expr(inner, ctx) {
                resources.push(ResourceDecl {
                    ty: None,
                    name: None,
                    init: Some(expr),
                    line,
                });
            }
        }
    }
    let body_node = concrete.child_node(SyntaxKind::Block)?;
    let body = extract_block(&body_node, ctx)?;
    let mut catches = Vec::new();
    for clause in concrete.children_nodes(SyntaxKind::CatchClause) {
        let mut types = Vec::new();
        if let Some(list) = clause.child_node(SyntaxKind::TypeList) {
            for node in list.children_nodes(SyntaxKind::TypeRef) {
                types.push(type_from_ref(&node, ctx));
            }
        }
        for node in clause.children_nodes(SyntaxKind::TypeRef) {
            types.push(type_from_ref(&node, ctx));
        }
        if types.is_empty() {
            types.push(JType::Object("java/lang/Throwable".into()));
        }
        let ty = types[0].clone();
        let name = clause
            .child_token(SyntaxKind::Ident)
            .map_or_else(String::new, |token| token.text().to_string());
        let catch_body = clause
            .child_node(SyntaxKind::Block)
            .and_then(|block| extract_block(&block, ctx))
            .unwrap_or(Block {
                statements: Vec::new(),
                line,
                closing_line: line,
            });
        let catch_line = clause
            .child_token(SyntaxKind::KwCatch)
            .map_or(line, |token| ctx.lines.line(token.range().start()));
        catches.push(CatchClause {
            ty,
            types,
            name,
            body: catch_body,
            line: catch_line,
        });
    }
    let finally = concrete
        .child_node(SyntaxKind::FinallyClause)
        .and_then(|clause| clause.child_node(SyntaxKind::Block))
        .and_then(|block| extract_block(&block, ctx));
    let end_line = ctx.lines.line(concrete.range().end().saturating_sub(1));
    Some(Stmt::Try {
        resources,
        body,
        catches,
        finally,
        end_line,
        line,
    })
}
