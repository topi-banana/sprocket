use super::*;

pub(crate) fn assign_expr_site_ids_expr(expr: &mut Expr, counter: &mut u32) {
    match expr {
        Expr::Field {
            receiver, site_id, ..
        } => {
            *site_id = *counter;
            *counter += 1;
            assign_expr_site_ids_expr(receiver, counter);
        }
        Expr::Call {
            callee,
            args,
            site_id,
            ..
        } => {
            *site_id = *counter;
            *counter += 1;
            assign_expr_site_ids_expr(callee, counter);
            for arg in args {
                assign_expr_site_ids_expr(arg, counter);
            }
        }
        Expr::New { receiver, args, .. } => {
            if let Some(receiver) = receiver {
                assign_expr_site_ids_expr(receiver, counter);
            }
            for arg in args {
                assign_expr_site_ids_expr(arg, counter);
            }
        }
        Expr::NewArray { dims, init, .. } => {
            for dim in dims.iter_mut().flatten() {
                assign_expr_site_ids_expr(dim, counter);
            }
            if let Some(init) = init {
                for item in init {
                    assign_expr_site_ids_expr(item, counter);
                }
            }
        }
        Expr::ArrayAccess { array, index, .. } => {
            assign_expr_site_ids_expr(array, counter);
            assign_expr_site_ids_expr(index, counter);
        }
        Expr::ArrayInit { elements, .. } => {
            for element in elements {
                assign_expr_site_ids_expr(element, counter);
            }
        }
        Expr::Instanceof { value, .. } => assign_expr_site_ids_expr(value, counter),
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
            assign_expr_site_ids_expr(expr, counter)
        }
        Expr::Binary { lhs, rhs, .. } => {
            assign_expr_site_ids_expr(lhs, counter);
            assign_expr_site_ids_expr(rhs, counter);
        }
        Expr::Assign { lhs, rhs, .. } => {
            assign_expr_site_ids_expr(lhs, counter);
            assign_expr_site_ids_expr(rhs, counter);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            assign_expr_site_ids_expr(cond, counter);
            assign_expr_site_ids_expr(then_expr, counter);
            assign_expr_site_ids_expr(else_expr, counter);
        }
        Expr::SuperQualifier(qualifier, _) => assign_expr_site_ids_expr(qualifier, counter),
        _ => {}
    }
}

pub(crate) fn assign_expr_site_ids_stmt(stmt: &mut Stmt, counter: &mut u32) {
    match stmt {
        Stmt::Block(block) => assign_expr_site_ids_block(block, counter),
        Stmt::LocalVar { declarations, .. } => {
            for declaration in declarations {
                if let Some(init) = declaration.init.as_mut() {
                    assign_expr_site_ids_expr(init, counter);
                }
            }
        }
        Stmt::Expr { expr, .. } => assign_expr_site_ids_expr(expr, counter),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                assign_expr_site_ids_expr(value, counter);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            assign_expr_site_ids_expr(cond, counter);
            assign_expr_site_ids_stmt(then_branch, counter);
            if let Some(else_branch) = else_branch {
                assign_expr_site_ids_stmt(else_branch, counter);
            }
        }
        Stmt::While { cond, body, .. } => {
            assign_expr_site_ids_expr(cond, counter);
            assign_expr_site_ids_stmt(body, counter);
        }
        Stmt::DoWhile { body, cond, .. } => {
            assign_expr_site_ids_stmt(body, counter);
            assign_expr_site_ids_expr(cond, counter);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for statement in init {
                assign_expr_site_ids_stmt(statement, counter);
            }
            if let Some(cond) = cond {
                assign_expr_site_ids_expr(cond, counter);
            }
            for expr in update {
                assign_expr_site_ids_expr(expr, counter);
            }
            assign_expr_site_ids_stmt(body, counter);
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            assign_expr_site_ids_expr(iterable, counter);
            assign_expr_site_ids_stmt(body, counter);
        }
        Stmt::Throw { value, .. } => assign_expr_site_ids_expr(value, counter),
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(init) = resource.init.as_mut() {
                    assign_expr_site_ids_expr(init, counter);
                }
            }
            assign_expr_site_ids_block(body, counter);
            for catch in catches {
                assign_expr_site_ids_block(&mut catch.body, counter);
            }
            if let Some(finally) = finally {
                assign_expr_site_ids_block(finally, counter);
            }
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            assign_expr_site_ids_expr(selector, counter);
            for case in cases {
                for label in case.labels.iter_mut().flatten() {
                    assign_expr_site_ids_expr(label, counter);
                }
                for statement in &mut case.statements {
                    assign_expr_site_ids_stmt(statement, counter);
                }
            }
        }
        Stmt::Assert { cond, message, .. } => {
            assign_expr_site_ids_expr(cond, counter);
            if let Some(message) = message {
                assign_expr_site_ids_expr(message, counter);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
    }
}

pub(crate) fn assign_expr_site_ids_block(block: &mut Block, counter: &mut u32) {
    for statement in &mut block.statements {
        assign_expr_site_ids_stmt(statement, counter);
    }
}

pub(crate) fn assign_expr_site_ids(classes: &mut [ClassDecl]) {
    let mut counter = 1u32;
    for class in classes {
        for item in class
            .static_init
            .iter_mut()
            .chain(class.instance_init.iter_mut())
        {
            match item {
                InitItem::Field { expr, .. } => assign_expr_site_ids_expr(expr, &mut counter),
                InitItem::Block(block) => assign_expr_site_ids_block(block, &mut counter),
            }
        }
        for method in &mut class.methods {
            if let Some(body) = method.body.as_mut() {
                assign_expr_site_ids_block(body, &mut counter);
            }
        }
        for constant in &mut class.enum_constants {
            for arg in &mut constant.args {
                assign_expr_site_ids_expr(arg, &mut counter);
            }
        }
    }
}
