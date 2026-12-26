use super::*;

pub(crate) fn extract_block(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<Block> {
    let line = node.child_token(SyntaxKind::LBrace).map_or_else(
        || ctx.lines.line(node.range().start()),
        |token| ctx.lines.line(token.range().start()),
    );
    let closing_line = node
        .child_token(SyntaxKind::RBrace)
        .map_or(line, |token| ctx.lines.line(token.range().start()));
    let mut statements = Vec::new();
    for statement in node.children_nodes(SyntaxKind::Statement) {
        if let Some(stmt) = extract_statement(&statement, ctx) {
            let ends_prologue = matches!(
                &stmt,
                Stmt::Expr {
                    expr: Expr::Call { callee, .. },
                    ..
                } if matches!(
                    callee.as_ref(),
                    Expr::Super(_) | Expr::This(_) | Expr::SuperQualifier(..) | Expr::QualifiedSuper(..)
                )
            );
            statements.push(stmt);
            if ends_prologue {
                ctx.in_ctor_prologue = false;
            }
        }
    }
    Some(Block {
        statements,
        line,
        closing_line,
    })
}
pub(crate) fn extract_statement(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<Stmt> {
    let concrete = node.first_child_node()?;
    let line = ctx.lines.line(concrete.range().start());
    match concrete.kind() {
        SyntaxKind::Block => extract_block(concrete, ctx).map(Stmt::Block),
        SyntaxKind::LocalVarDeclStmt => {
            let type_node = concrete.child_node(SyntaxKind::TypeRef);
            let gtype_sig = type_node.as_ref().map(|ty| type_signature(ty, ctx));
            let ty = match type_node {
                Some(ty) => type_from_ref(&ty, ctx),
                None => {
                    ctx.error(concrete, "missing variable type");
                    JType::Object("java/lang/Object".into())
                }
            };
            let declarations = extract_local_declarations(concrete, ctx);
            Some(Stmt::LocalVar {
                ty,
                gtype_sig,
                declarations,
                line,
                flags: parse_modifiers(concrete),
            })
        }
        SyntaxKind::ExprStmt => {
            let expr = concrete.child_node(SyntaxKind::Expr)?;
            let expr = extract_expr(&expr, ctx)?;
            Some(Stmt::Expr { expr, line })
        }
        SyntaxKind::ReturnStmt => {
            let value = match concrete.child_node(SyntaxKind::Expr) {
                Some(expr) => Some(extract_expr(&expr, ctx)?),
                None => None,
            };
            Some(Stmt::Return { value, line })
        }
        SyntaxKind::IfStmt => {
            let cond = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            let then_statement = concrete
                .children_nodes(SyntaxKind::Statement)
                .into_iter()
                .next()
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty(0)), Box::new);
            let else_branch = concrete
                .child_node(SyntaxKind::ElseClause)
                .and_then(|clause| clause.child_node(SyntaxKind::Statement))
                .and_then(|statement| extract_statement(&statement, ctx))
                .map(Box::new);
            Some(Stmt::If {
                cond,
                then_branch: then_statement,
                else_branch,
                line,
            })
        }
        SyntaxKind::WhileStmt => {
            let cond = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty(0)), Box::new);
            Some(Stmt::While { cond, body, line })
        }
        SyntaxKind::DoWhileStmt => {
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty(0)), Box::new);
            let cond = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            Some(Stmt::DoWhile { body, cond, line })
        }
        SyntaxKind::ForStmt => {
            let mut init = Vec::new();
            if let Some(for_init) = concrete.child_node(SyntaxKind::ForInit) {
                if let Some(decl) = for_init.child_node(SyntaxKind::LocalVarDeclNoSemi) {
                    let type_node = decl.child_node(SyntaxKind::TypeRef);
                    let gtype_sig = type_node.as_ref().map(|ty| type_signature(ty, ctx));
                    let ty = type_node.map_or(JType::Object("java/lang/Object".into()), |ty| {
                        type_from_ref(&ty, ctx)
                    });
                    let declarations = extract_local_declarations(&decl, ctx);
                    init.push(Stmt::LocalVar {
                        ty,
                        gtype_sig,
                        declarations,
                        line,
                        flags: parse_modifiers(&decl),
                    });
                } else if let Some(list) = for_init.child_node(SyntaxKind::ExprList) {
                    for expr in list.children_nodes(SyntaxKind::Expr) {
                        if let Some(expr) = extract_expr(&expr, ctx) {
                            init.push(Stmt::Expr { expr, line });
                        }
                    }
                }
            }
            let cond = concrete
                .child_node(SyntaxKind::Expr)
                .and_then(|expr| extract_expr(&expr, ctx));
            let mut update = Vec::new();
            for list in concrete.children_nodes(SyntaxKind::ExprList) {
                for expr in list.children_nodes(SyntaxKind::Expr) {
                    if let Some(expr) = extract_expr(&expr, ctx) {
                        update.push(expr);
                    }
                }
            }
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty(0)), Box::new);
            Some(Stmt::For {
                init,
                cond,
                update,
                body,
                line,
            })
        }
        SyntaxKind::BreakStmt => Some(Stmt::Break { line }),
        SyntaxKind::ContinueStmt => Some(Stmt::Continue { line }),
        SyntaxKind::AssertStmt => {
            let mut exprs = concrete.children_nodes(SyntaxKind::Expr).into_iter();
            let cond = exprs.next()?;
            let cond = extract_expr(&cond, ctx)?;
            let message = exprs.next().and_then(|expr| extract_expr(&expr, ctx));
            Some(Stmt::Assert {
                cond,
                message,
                line,
            })
        }
        SyntaxKind::SwitchStmt => {
            let selector = concrete.child_node(SyntaxKind::Expr)?;
            let selector = extract_expr(&selector, ctx)?;
            let mut cases = Vec::new();
            for case in concrete.children_nodes(SyntaxKind::SwitchCase) {
                let label_node = case.child_node(SyntaxKind::SwitchLabel);
                let is_arrow = label_node
                    .as_ref()
                    .is_some_and(|label| label.child_token(SyntaxKind::Arrow).is_some());
                let mut labels = Vec::new();
                if let Some(label_node) = label_node {
                    if label_node.child_token(SyntaxKind::KwDefault).is_some() {
                        labels.push(None);
                    } else if let Some(list) = label_node.child_node(SyntaxKind::ExprList) {
                        for expr in list.children_nodes(SyntaxKind::Expr) {
                            if let Some(expr) = extract_expr(&expr, ctx) {
                                labels.push(Some(expr));
                            }
                        }
                    } else if let Some(expr) = label_node.child_node(SyntaxKind::Expr) {
                        if let Some(expr) = extract_expr(&expr, ctx) {
                            labels.push(Some(expr));
                        }
                    }
                }
                let mut statements = Vec::new();
                for statement in case.children_nodes(SyntaxKind::Statement) {
                    if let Some(stmt) = extract_statement(&statement, ctx) {
                        statements.push(stmt);
                    }
                }
                cases.push(SwitchCaseDecl {
                    labels,
                    statements,
                    is_arrow,
                });
            }
            Some(Stmt::Switch {
                selector,
                cases,
                line,
            })
        }
        SyntaxKind::ThrowStmt => {
            let value = concrete.child_node(SyntaxKind::Expr)?;
            let value = extract_expr(&value, ctx)?;
            Some(Stmt::Throw { value, line })
        }
        SyntaxKind::TryStmt => extract_try_statement(concrete, line, ctx),
        SyntaxKind::EmptyStmt => Some(Stmt::Empty(line)),
        SyntaxKind::EnhancedForStmt => {
            let var_type_node = concrete.child_node(SyntaxKind::TypeRef);
            let gtype_sig = var_type_node.as_ref().map(|ty| type_signature(ty, ctx));
            let var_ty = match var_type_node {
                Some(ty) => type_from_ref(&ty, ctx),
                None => {
                    ctx.error(concrete, "missing enhanced for variable type");
                    JType::Object("java/lang/Object".into())
                }
            };
            let var_name = concrete
                .child_token(SyntaxKind::Ident)
                .map_or_else(String::new, |token| token.text().to_string());
            let iterable = concrete.child_node(SyntaxKind::Expr)?;
            let iterable = extract_expr(&iterable, ctx)?;
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty(0)), Box::new);
            Some(Stmt::EnhancedFor {
                var_name,
                var_ty,
                gtype_sig,
                iterable,
                body,
                line,
            })
        }
        SyntaxKind::TypeDecl => extract_local_type_decl(concrete, ctx),
        other => {
            ctx.error(
                concrete,
                format!("statement `{other:?}` is not supported by the built-in compiler"),
            );
            None
        }
    }
}
pub(crate) fn extract_local_declarations(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<LocalDeclaration> {
    let mut declarations = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::VarDeclList) else {
        return declarations;
    };
    for declarator in list.children_nodes(SyntaxKind::VarDeclarator) {
        let Some(name) = declarator.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let init = declarator
            .child_node(SyntaxKind::Expr)
            .and_then(|expr| extract_expr(&expr, ctx));
        declarations.push(LocalDeclaration {
            name: name.text().to_string(),
            dims: trailing_array_dims(&declarator),
            init,
            line: ctx.lines.line(declarator.range().start()),
        });
    }
    declarations
}
pub(crate) fn extract_explicit_type_args(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<JType> {
    let mut result = Vec::new();
    if let Some(list) = node.child_node(SyntaxKind::TypeArgList) {
        for arg in list.children_nodes(SyntaxKind::TypeArg) {
            if let Some(ty) = arg.child_node(SyntaxKind::TypeRef) {
                result.push(type_from_ref(&ty, ctx));
            }
        }
    }
    result
}
