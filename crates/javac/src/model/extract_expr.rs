use super::*;

pub(crate) fn extract_expr(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<Expr> {
    let concrete = if node.kind() == SyntaxKind::Expr {
        node.first_child_node().unwrap_or(node)
    } else {
        node
    };
    let line = ctx.lines.line(concrete.range().start());
    match concrete.kind() {
        SyntaxKind::LiteralExpr => {
            let literal = concrete.child_node(SyntaxKind::Literal)?;
            let token = literal.first_token()?;
            match token.kind() {
                SyntaxKind::IntLiteral => Some(Expr::IntLit(parse_int(token.text())? as i32, line)),
                SyntaxKind::LongLiteral => Some(Expr::LongLit(parse_int(token.text())?, line)),
                SyntaxKind::FloatLiteral => {
                    Some(Expr::FloatLit(parse_float(token.text())?.to_bits(), line))
                }
                SyntaxKind::DoubleLiteral => {
                    Some(Expr::DoubleLit(parse_double(token.text())?.to_bits(), line))
                }
                SyntaxKind::CharLiteral => {
                    Some(Expr::CharLit(parse_char(token.text())? as u16, line))
                }
                SyntaxKind::StringLiteral => {
                    Some(Expr::StringLit(parse_string(token.text())?, line))
                }
                SyntaxKind::KwTrue => Some(Expr::BoolLit(true, line)),
                SyntaxKind::KwFalse => Some(Expr::BoolLit(false, line)),
                SyntaxKind::KwNull => Some(Expr::NullLit(line)),
                other => {
                    ctx.error(concrete, format!("unsupported literal `{other:?}`"));
                    None
                }
            }
        }
        SyntaxKind::NameExpr => {
            let token = concrete.child_token(SyntaxKind::Ident)?;
            Some(Expr::Name(token.text().to_string(), line))
        }
        SyntaxKind::ThisExpr => Some(Expr::This(line)),
        SyntaxKind::SuperExpr => Some(Expr::Super(line)),
        SyntaxKind::ParenExpr => {
            let inner = concrete.child_node(SyntaxKind::Expr)?;
            extract_expr(&inner, ctx)
        }
        SyntaxKind::FieldAccessExpr => {
            let receiver = concrete.child_node(SyntaxKind::Expr)?;
            let receiver = extract_expr(&receiver, ctx)?;
            let member = concrete
                .child_token(SyntaxKind::Ident)
                .map(|token| token.text().to_string())
                .or_else(|| {
                    concrete
                        .child_node(SyntaxKind::NameExpr)
                        .and_then(|node| node.first_token().map(|token| token.text().to_string()))
                })?;
            if member == "this" {
                if let Expr::Name(name, _) = &receiver {
                    return Some(Expr::QualifiedThis(name.clone(), line));
                }
                return Some(Expr::This(line));
            }
            if member == "super" {
                if let Expr::Name(name, _) = &receiver {
                    if name_is_type_in_scope(name, ctx) {
                        return Some(Expr::QualifiedSuper(name.clone(), line));
                    }
                    return Some(Expr::SuperQualifier(Box::new(receiver), line));
                }
                return Some(Expr::SuperQualifier(Box::new(receiver), line));
            }
            let type_args = concrete
                .child_node(SyntaxKind::TypeArgs)
                .map(|args| extract_explicit_type_args(&args, ctx))
                .unwrap_or_default();
            Some(Expr::Field {
                receiver: Box::new(receiver),
                name: member,
                type_args,
                site_id: 0,
                line,
            })
        }
        SyntaxKind::ClassLiteralExpr => {
            let ty = concrete
                .child_node(SyntaxKind::TypeRef)
                .map_or(JType::Object("java/lang/Object".into()), |ty| {
                    type_from_ref(&ty, ctx)
                });
            Some(Expr::ClassLit { ty, line })
        }
        SyntaxKind::CallExpr => {
            let callee = concrete.child_node(SyntaxKind::Expr)?;
            let callee = extract_expr(&callee, ctx)?;
            let arg_list = concrete.child_node(SyntaxKind::ArgList);
            let call_line = arg_list
                .as_ref()
                .map_or(line, |list| ctx.lines.line(list.range().start()));
            let mut args = Vec::new();
            if let Some(list) = arg_list {
                for arg in list.children_nodes(SyntaxKind::Expr) {
                    if let Some(arg) = extract_expr(&arg, ctx) {
                        args.push(arg);
                    }
                }
            }
            Some(Expr::Call {
                callee: Box::new(callee),
                args,
                site_id: 0,
                line: call_line,
            })
        }
        SyntaxKind::NewExpr => {
            let receiver = concrete
                .child_node(SyntaxKind::Expr)
                .and_then(|expr| extract_expr(&expr, ctx))
                .map(Box::new);
            let ty = concrete.child_node(SyntaxKind::TypeRef)?;
            let type_name = type_from_ref(&ty, ctx);
            let type_name = match type_name {
                JType::Object(name) => name,
                other => {
                    ctx.error(
                        concrete,
                        format!("unsupported `new` type {}", other.descriptor()),
                    );
                    return None;
                }
            };
            let mut args = Vec::new();
            if let Some(list) = concrete.child_node(SyntaxKind::ArgList) {
                for arg in list.children_nodes(SyntaxKind::Expr) {
                    if let Some(arg) = extract_expr(&arg, ctx) {
                        args.push(arg);
                    }
                }
            }
            if concrete.child_node(SyntaxKind::ClassBody).is_some() {
                ctx.error(concrete, "anonymous classes are not supported");
                return None;
            }
            let type_sig = Some(type_signature(&ty, ctx));
            Some(Expr::New {
                receiver,
                type_name,
                type_sig,
                args,
                line,
            })
        }
        SyntaxKind::NewArrayExpr => {
            let element = concrete
                .child_node(SyntaxKind::TypeRef)
                .map_or(JType::Int, |ty| type_from_ref(&ty, ctx));
            let mut dims = Vec::new();
            for dim in concrete.children_nodes(SyntaxKind::ArrayDim) {
                let size = dim
                    .child_node(SyntaxKind::Expr)
                    .and_then(|expr| extract_expr(&expr, ctx));
                dims.push(size);
            }
            let init = concrete
                .child_node(SyntaxKind::ArrayInit)
                .map(|init| extract_array_init_elements(&init, ctx));
            Some(Expr::NewArray {
                element,
                dims,
                init,
                line,
            })
        }
        SyntaxKind::ArrayAccessExpr => {
            let mut exprs = concrete.children_nodes(SyntaxKind::Expr);
            if exprs.len() < 2 {
                return None;
            }
            let index = exprs.pop()?;
            let array = exprs.pop()?;
            Some(Expr::ArrayAccess {
                array: Box::new(extract_expr(&array, ctx)?),
                index: Box::new(extract_expr(&index, ctx)?),
                line,
            })
        }
        SyntaxKind::ArrayInit => {
            let elements = extract_array_init_elements(concrete, ctx);
            Some(Expr::ArrayInit { elements, line })
        }
        SyntaxKind::InstanceofExpr => {
            let value = concrete.child_node(SyntaxKind::Expr)?;
            let ty = concrete.child_node(SyntaxKind::TypeRef)?;
            Some(Expr::Instanceof {
                value: Box::new(extract_expr(&value, ctx)?),
                ty: type_from_ref(&ty, ctx),
                line,
            })
        }
        SyntaxKind::UnaryExpr => extract_unary_expr(concrete, line, ctx),
        SyntaxKind::PostfixExpr => extract_postfix_expr(concrete, line, ctx),
        SyntaxKind::BinaryExpr => extract_binary_expr(concrete, line, ctx),
        SyntaxKind::AssignmentExpr => extract_assignment_expr(concrete, line, ctx),
        SyntaxKind::TernaryExpr => {
            let exprs = concrete.children_nodes(SyntaxKind::Expr);
            if exprs.len() < 3 {
                return None;
            }
            Some(Expr::Ternary {
                cond: Box::new(extract_expr(&exprs[0], ctx)?),
                then_expr: Box::new(extract_expr(&exprs[1], ctx)?),
                else_expr: Box::new(extract_expr(&exprs[2], ctx)?),
                line,
            })
        }
        SyntaxKind::CastExpr => {
            let ty = concrete.child_node(SyntaxKind::TypeRef)?;
            let ty = type_from_ref(&ty, ctx);
            let extra_bounds: Vec<JType> = concrete
                .children_nodes(SyntaxKind::TypeRef)
                .into_iter()
                .skip(1)
                .map(|bound| type_from_ref(&bound, ctx))
                .collect();
            let expr = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            Some(Expr::Cast {
                ty,
                extra_bounds,
                expr: Box::new(expr),
                line,
            })
        }
        other => {
            ctx.error(
                concrete,
                format!("expression `{other:?}` is not supported by the built-in compiler"),
            );
            None
        }
    }
}
