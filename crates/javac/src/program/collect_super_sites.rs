use super::*;

pub(crate) fn collect_super_sites_init(
    item: &InitItem,
    class: &str,
    out: &mut Vec<SuperAccessSite>,
) {
    match item {
        InitItem::Field { expr, .. } => collect_super_sites_expr(expr, class, out),
        InitItem::Block(block) => collect_super_sites_block(block, class, out),
    }
}

pub(crate) fn collect_super_sites_block(
    block: &Block,
    class: &str,
    out: &mut Vec<SuperAccessSite>,
) {
    for statement in &block.statements {
        collect_super_sites_stmt(statement, class, out);
    }
}

pub(crate) fn collect_super_sites_stmt(
    statement: &Stmt,
    class: &str,
    out: &mut Vec<SuperAccessSite>,
) {
    match statement {
        Stmt::Block(block) => collect_super_sites_block(block, class, out),
        Stmt::LocalVar { declarations, .. } => {
            for declaration in declarations {
                if let Some(init) = &declaration.init {
                    collect_super_sites_expr(init, class, out);
                }
            }
        }
        Stmt::Expr { expr, .. } => collect_super_sites_expr(expr, class, out),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                collect_super_sites_expr(value, class, out);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            collect_super_sites_expr(cond, class, out);
            collect_super_sites_stmt(then_branch, class, out);
            if let Some(branch) = else_branch {
                collect_super_sites_stmt(branch, class, out);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_super_sites_expr(cond, class, out);
            collect_super_sites_stmt(body, class, out);
        }
        Stmt::DoWhile { body, cond, .. } => {
            collect_super_sites_stmt(body, class, out);
            collect_super_sites_expr(cond, class, out);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for statement in init {
                collect_super_sites_stmt(statement, class, out);
            }
            if let Some(cond) = cond {
                collect_super_sites_expr(cond, class, out);
            }
            for expr in update {
                collect_super_sites_expr(expr, class, out);
            }
            collect_super_sites_stmt(body, class, out);
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            collect_super_sites_expr(iterable, class, out);
            collect_super_sites_stmt(body, class, out);
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            collect_super_sites_expr(selector, class, out);
            for case in cases {
                for label in case.labels.iter().flatten() {
                    collect_super_sites_expr(label, class, out);
                }
                for statement in &case.statements {
                    collect_super_sites_stmt(statement, class, out);
                }
            }
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(init) = &resource.init {
                    collect_super_sites_expr(init, class, out);
                }
            }
            collect_super_sites_block(body, class, out);
            for catch in catches {
                collect_super_sites_block(&catch.body, class, out);
            }
            if let Some(finally) = finally {
                collect_super_sites_block(finally, class, out);
            }
        }
        Stmt::Throw { value, .. } => collect_super_sites_expr(value, class, out),
        Stmt::Assert { cond, message, .. } => {
            collect_super_sites_expr(cond, class, out);
            if let Some(message) = message {
                collect_super_sites_expr(message, class, out);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
    }
}

pub(crate) fn collect_super_sites_expr(expr: &Expr, class: &str, out: &mut Vec<SuperAccessSite>) {
    match expr {
        Expr::Assign { op, lhs, rhs, .. } => {
            if let Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } = lhs.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                let kind = match op {
                    AssignOp::Assign => SuperSiteKind::FieldSet,
                    _ => SuperSiteKind::FieldBinary(*op),
                };
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind,
                    site_id: *site_id,
                });
                collect_super_sites_expr(rhs, class, out);
                return;
            }
            collect_super_sites_expr(lhs, class, out);
            collect_super_sites_expr(rhs, class, out);
        }
        Expr::Unary { op, expr, .. }
            if matches!(
                op,
                UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec
            ) =>
        {
            if let Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } = expr.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::FieldUnary { op: *op },
                    site_id: *site_id,
                });
                return;
            }
            collect_super_sites_expr(expr, class, out);
        }
        Expr::Field {
            receiver,
            name,
            site_id,
            ..
        } => {
            if let Expr::QualifiedSuper(target, _) = receiver.as_ref() {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::FieldGet,
                    site_id: *site_id,
                });
            } else {
                collect_super_sites_expr(receiver, class, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } = callee.as_ref()
                && let Expr::QualifiedSuper(target, _) = receiver.as_ref()
            {
                out.push(SuperAccessSite {
                    class: class.to_string(),
                    target: target.clone(),
                    name: name.clone(),
                    kind: SuperSiteKind::MethodCall {
                        arg_count: args.len(),
                    },
                    site_id: *site_id,
                });
            } else {
                collect_super_sites_expr(callee, class, out);
            }
            for arg in args {
                collect_super_sites_expr(arg, class, out);
            }
        }
        Expr::New { receiver, args, .. } => {
            if let Some(receiver) = receiver {
                collect_super_sites_expr(receiver, class, out);
            }
            for arg in args {
                collect_super_sites_expr(arg, class, out);
            }
        }
        Expr::NewArray { dims, init, .. } => {
            for dim in dims.iter().flatten() {
                collect_super_sites_expr(dim, class, out);
            }
            if let Some(init) = init {
                for item in init {
                    collect_super_sites_expr(item, class, out);
                }
            }
        }
        Expr::ArrayAccess { array, index, .. } => {
            collect_super_sites_expr(array, class, out);
            collect_super_sites_expr(index, class, out);
        }
        Expr::ArrayInit { elements, .. } => {
            for element in elements {
                collect_super_sites_expr(element, class, out);
            }
        }
        Expr::Instanceof { value, .. } => collect_super_sites_expr(value, class, out),
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
            collect_super_sites_expr(expr, class, out);
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_super_sites_expr(lhs, class, out);
            collect_super_sites_expr(rhs, class, out);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            collect_super_sites_expr(cond, class, out);
            collect_super_sites_expr(then_expr, class, out);
            collect_super_sites_expr(else_expr, class, out);
        }
        _ => {}
    }
}
