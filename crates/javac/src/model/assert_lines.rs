use super::*;

pub(crate) fn first_assert_line_class(class: &ClassDecl) -> Option<u32> {
    let mut result: Option<u32> = None;
    let mut consider = |line: u32| {
        result = Some(result.map_or(line, |old| old.min(line)));
    };
    for method in &class.methods {
        if let Some(body) = &method.body {
            first_assert_line_block(body, &mut consider);
        }
    }
    for item in class.static_init.iter().chain(class.instance_init.iter()) {
        match item {
            InitItem::Block(block) => first_assert_line_block(block, &mut consider),
            InitItem::Field { expr, .. } => first_assert_line_expr(expr, &mut consider),
        }
    }
    result
}
pub(crate) fn first_assert_line_block(block: &Block, consider: &mut impl FnMut(u32)) {
    for statement in &block.statements {
        first_assert_line_stmt(statement, consider);
    }
}
pub(crate) fn first_assert_line_stmt(statement: &Stmt, consider: &mut impl FnMut(u32)) {
    match statement {
        Stmt::Block(block) => first_assert_line_block(block, consider),
        Stmt::LocalVar { declarations, .. } => {
            for declaration in declarations {
                if let Some(init) = &declaration.init {
                    first_assert_line_expr(init, consider);
                }
            }
        }
        Stmt::Expr { expr, .. } => first_assert_line_expr(expr, consider),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                first_assert_line_expr(value, consider);
            }
        }
        Stmt::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            first_assert_line_expr(cond, consider);
            first_assert_line_stmt(then_branch, consider);
            if let Some(branch) = else_branch {
                first_assert_line_stmt(branch, consider);
            }
        }
        Stmt::While { cond, body, .. } => {
            first_assert_line_expr(cond, consider);
            first_assert_line_stmt(body, consider);
        }
        Stmt::DoWhile { body, cond, .. } => {
            first_assert_line_stmt(body, consider);
            first_assert_line_expr(cond, consider);
        }
        Stmt::For {
            init,
            cond,
            update,
            body,
            ..
        } => {
            for stmt in init {
                first_assert_line_stmt(stmt, consider);
            }
            if let Some(cond) = cond {
                first_assert_line_expr(cond, consider);
            }
            for expr in update {
                first_assert_line_expr(expr, consider);
            }
            first_assert_line_stmt(body, consider);
        }
        Stmt::EnhancedFor { iterable, body, .. } => {
            first_assert_line_expr(iterable, consider);
            first_assert_line_stmt(body, consider);
        }
        Stmt::Throw { value, .. } => first_assert_line_expr(value, consider),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            first_assert_line_block(body, consider);
            for clause in catches {
                first_assert_line_block(&clause.body, consider);
            }
            if let Some(block) = finally {
                first_assert_line_block(block, consider);
            }
        }
        Stmt::Switch {
            selector, cases, ..
        } => {
            first_assert_line_expr(selector, consider);
            for case in cases {
                for stmt in &case.statements {
                    first_assert_line_stmt(stmt, consider);
                }
            }
        }
        Stmt::Assert { line, .. } => consider(*line),
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
    }
}
pub(crate) fn first_assert_line_expr(expr: &Expr, _consider: &mut impl FnMut(u32)) {
    match expr {
        Expr::Field { receiver, .. } => first_assert_line_expr(receiver, _consider),
        Expr::Call { callee, args, .. } => {
            first_assert_line_expr(callee, _consider);
            for arg in args {
                first_assert_line_expr(arg, _consider);
            }
        }
        Expr::New { receiver, args, .. } => {
            if let Some(receiver) = receiver {
                first_assert_line_expr(receiver, _consider);
            }
            for arg in args {
                first_assert_line_expr(arg, _consider);
            }
        }
        Expr::NewArray { dims, init, .. } => {
            for dim in dims.iter().flatten() {
                first_assert_line_expr(dim, _consider);
            }
            if let Some(items) = init {
                for item in items {
                    first_assert_line_expr(item, _consider);
                }
            }
        }
        Expr::ArrayAccess { array, index, .. } => {
            first_assert_line_expr(array, _consider);
            first_assert_line_expr(index, _consider);
        }
        Expr::ArrayInit { elements, .. } => {
            for element in elements {
                first_assert_line_expr(element, _consider);
            }
        }
        Expr::Instanceof { value, .. } => first_assert_line_expr(value, _consider),
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
            first_assert_line_expr(expr, _consider)
        }
        Expr::Binary { lhs, rhs, .. } => {
            first_assert_line_expr(lhs, _consider);
            first_assert_line_expr(rhs, _consider);
        }
        Expr::Assign { lhs, rhs, .. } => {
            first_assert_line_expr(lhs, _consider);
            first_assert_line_expr(rhs, _consider);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            first_assert_line_expr(cond, _consider);
            first_assert_line_expr(then_expr, _consider);
            first_assert_line_expr(else_expr, _consider);
        }
        _ => {}
    }
}
