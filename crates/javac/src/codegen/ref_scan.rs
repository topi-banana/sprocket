use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn scan_block_refs(&mut self, block: &Block, out: &mut Vec<String>) {
        self.push_scope();
        for statement in &block.statements {
            self.scan_stmt_refs(statement, out);
        }
        self.pop_scope();
    }
    pub(crate) fn scan_stmt_refs(&mut self, statement: &Stmt, out: &mut Vec<String>) {
        match statement {
            Stmt::Block(block) => self.scan_block_refs(block, out),
            Stmt::LocalVar {
                ty, declarations, ..
            } => {
                for declaration in declarations {
                    if let Some(init) = &declaration.init {
                        self.scan_expr_refs(init, out);
                    }
                    let mut declared = ty.clone();
                    for _ in 0..declaration.dims {
                        declared = JType::Array(Box::new(declared));
                    }
                    self.declare_local(&declaration.name, declared, 0, 0);
                }
            }
            Stmt::Expr { expr, .. } => self.scan_expr_refs(expr, out),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.scan_expr_refs(value, out);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_expr_refs(cond, out);
                if self.eval_const_int(cond).is_some() {
                    self.scan_const_field_refs(cond, out);
                }
                self.scan_stmt_refs(then_branch, out);
                if let Some(branch) = else_branch {
                    self.scan_stmt_refs(branch, out);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.scan_expr_refs(cond, out);
                self.scan_stmt_refs(body, out);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.scan_stmt_refs(body, out);
                self.scan_expr_refs(cond, out);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.push_scope();
                for stmt in init {
                    self.scan_stmt_refs(stmt, out);
                }
                if let Some(cond) = cond {
                    self.scan_expr_refs(cond, out);
                }
                for expr in update {
                    self.scan_expr_refs(expr, out);
                }
                self.scan_stmt_refs(body, out);
                self.pop_scope();
            }
            Stmt::EnhancedFor {
                var_name,
                var_ty,
                iterable,
                body,
                ..
            } => {
                self.scan_expr_refs(iterable, out);
                self.push_scope();
                self.declare_local(var_name, var_ty.clone(), 0, 0);
                self.scan_stmt_refs(body, out);
                self.pop_scope();
            }
            Stmt::Throw { value, .. } => self.scan_expr_refs(value, out),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                ..
            } => {
                self.push_scope();
                for resource in resources {
                    if let Some(init) = &resource.init {
                        self.scan_expr_refs(init, out);
                    }
                    if let Some(name) = &resource.name {
                        let ty = resource
                            .ty
                            .clone()
                            .unwrap_or_else(|| JType::Object("java/lang/Object".into()));
                        self.declare_local(name, ty, 0, 0);
                    }
                }
                self.scan_block_refs(body, out);
                for clause in catches {
                    self.push_scope();
                    self.declare_local(&clause.name, clause.ty.clone(), 0, 0);
                    self.scan_block_refs(&clause.body, out);
                    self.pop_scope();
                }
                if let Some(block) = finally {
                    self.scan_block_refs(block, out);
                }
                self.pop_scope();
            }
            Stmt::Switch {
                selector, cases, ..
            } => {
                self.scan_expr_refs(selector, out);
                for case in cases {
                    for label in case.labels.iter().flatten() {
                        self.scan_expr_refs(label, out);
                    }
                    for stmt in &case.statements {
                        self.scan_stmt_refs(stmt, out);
                    }
                }
            }
            Stmt::Assert { cond, message, .. } => {
                self.scan_expr_refs(cond, out);
                if let Some(message) = message {
                    self.scan_expr_refs(message, out);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
        }
    }
    pub(crate) fn scan_const_field_refs(&self, expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_const_field_refs(lhs, out);
                self.scan_const_field_refs(rhs, out);
            }
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.scan_const_field_refs(expr, out);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_const_field_refs(cond, out);
                self.scan_const_field_refs(then_expr, out);
                self.scan_const_field_refs(else_expr, out);
            }
            Expr::Field { receiver, .. } => {
                if let JType::Object(name) = self.expr_type(receiver) {
                    if !name.is_empty() {
                        out.push(name);
                    }
                }
            }
            Expr::Name(name, _) => {
                if let Some(field) = self.lookup_field_in_current(name)
                    && !field.owner.is_empty()
                {
                    out.push(field.owner);
                }
            }
            _ => {}
        }
    }
    pub(crate) fn scan_expr_refs(&mut self, expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_expr_refs(lhs, out);
                self.scan_expr_refs(rhs, out);
            }
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.scan_expr_refs(expr, out);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr_refs(cond, out);
                if self.eval_const_int(cond).is_some() {
                    self.scan_const_field_refs(cond, out);
                }
                self.scan_expr_refs(then_expr, out);
                self.scan_expr_refs(else_expr, out);
            }
            Expr::Assign { lhs, rhs, .. } => {
                self.scan_expr_refs(lhs, out);
                self.scan_expr_refs(rhs, out);
            }
            Expr::Field { receiver, .. } => {
                self.scan_expr_refs(receiver, out);
            }
            Expr::Name(name, _) => {
                if self.active_local(name).is_some() {
                    return;
                }
                if let Some(field) = self.lookup_field_in_current(name)
                    && field.flags & 0x0010 != 0
                    && field.constant.is_some()
                    && field.owner != self.class.internal_name
                    && !is_subtype(
                        &JType::Object(self.class.internal_name.clone()),
                        &JType::Object(field.owner.clone()),
                        &self.program.classes,
                    )
                {
                    out.push(field.owner);
                }
            }
            Expr::Call { callee, args, .. } => {
                self.scan_expr_refs(callee, out);
                for arg in args {
                    self.scan_expr_refs(arg, out);
                }
            }
            Expr::New { receiver, args, .. } => {
                if let Some(receiver) = receiver {
                    self.scan_expr_refs(receiver, out);
                }
                for arg in args {
                    self.scan_expr_refs(arg, out);
                }
            }
            Expr::NewArray { dims, init, .. } => {
                for dim in dims.iter().flatten() {
                    self.scan_expr_refs(dim, out);
                }
                if let Some(items) = init {
                    for item in items {
                        self.scan_expr_refs(item, out);
                    }
                }
            }
            Expr::ArrayAccess { array, index, .. } => {
                self.scan_expr_refs(array, out);
                self.scan_expr_refs(index, out);
            }
            Expr::ArrayInit { elements, .. } => {
                for element in elements {
                    self.scan_expr_refs(element, out);
                }
            }
            Expr::Instanceof { value, .. } => self.scan_expr_refs(value, out),
            _ => {}
        }
    }
}
