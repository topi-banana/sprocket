use super::*;

impl<'a, 'm> FreeVarScanner<'a, 'm> {
    pub(crate) fn scan_block(
        &mut self,
        block: &Block,
        env: &ScanEnv,
        field_chain: &[String],
        constructor_super: Option<&str>,
    ) {
        self.scan_statements(&block.statements, env, field_chain, constructor_super);
    }

    pub(crate) fn scan_statements(
        &mut self,
        statements: &[Stmt],
        env: &ScanEnv,
        field_chain: &[String],
        constructor_super: Option<&str>,
    ) {
        for statement in statements {
            self.scan_stmt(statement, env, field_chain, constructor_super);
        }
    }

    pub(crate) fn scan_stmt(
        &mut self,
        statement: &Stmt,
        env: &ScanEnv,
        field_chain: &[String],
        constructor_super: Option<&str>,
    ) {
        match statement {
            Stmt::Block(block) => self.scan_block(block, env, field_chain, constructor_super),
            Stmt::LocalVar { declarations, .. } => {
                for declaration in declarations {
                    if let Some(init) = &declaration.init {
                        self.scan_expr(init, env, field_chain);
                    }
                }
            }
            Stmt::Expr { expr, .. } => {
                if let Some(super_name) = constructor_super
                    && let Expr::Call { callee, args, .. } = expr
                    && matches!(callee.as_ref(), Expr::Super(_) | Expr::SuperQualifier(..))
                {
                    self.add_class_freevars(super_name);
                    if let Expr::SuperQualifier(qualifier, _) = callee.as_ref() {
                        self.scan_expr(qualifier, env, field_chain);
                    }
                    for arg in args {
                        self.scan_expr(arg, env, field_chain);
                    }
                    return;
                }
                self.scan_expr(expr, env, field_chain);
            }
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.scan_expr(value, env, field_chain);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_expr(cond, env, field_chain);
                self.scan_stmt(then_branch, env, field_chain, constructor_super);
                if let Some(else_branch) = else_branch {
                    self.scan_stmt(else_branch, env, field_chain, constructor_super);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.scan_expr(cond, env, field_chain);
                self.scan_stmt(body, env, field_chain, constructor_super);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.scan_stmt(body, env, field_chain, constructor_super);
                self.scan_expr(cond, env, field_chain);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.scan_statements(init, env, field_chain, constructor_super);
                if let Some(cond) = cond {
                    self.scan_expr(cond, env, field_chain);
                }
                for expr in update {
                    self.scan_expr(expr, env, field_chain);
                }
                self.scan_stmt(body, env, field_chain, constructor_super);
            }
            Stmt::EnhancedFor { iterable, body, .. } => {
                self.scan_expr(iterable, env, field_chain);
                self.scan_stmt(body, env, field_chain, constructor_super);
            }
            Stmt::Throw { value, .. } => self.scan_expr(value, env, field_chain),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                ..
            } => {
                for resource in resources {
                    if let Some(init) = &resource.init {
                        self.scan_expr(init, env, field_chain);
                    }
                }
                self.scan_block(body, env, field_chain, constructor_super);
                for catch in catches {
                    self.scan_block(&catch.body, env, field_chain, constructor_super);
                }
                if let Some(finally) = finally {
                    self.scan_block(finally, env, field_chain, constructor_super);
                }
            }
            Stmt::Switch {
                selector, cases, ..
            } => {
                self.scan_expr(selector, env, field_chain);
                for case in cases {
                    for label in case.labels.iter().flatten() {
                        self.scan_expr(label, env, field_chain);
                    }
                    self.scan_statements(&case.statements, env, field_chain, constructor_super);
                }
            }
            Stmt::Assert { cond, message, .. } => {
                self.scan_expr(cond, env, field_chain);
                if let Some(message) = message {
                    self.scan_expr(message, env, field_chain);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
        }
    }

    pub(crate) fn scan_expr(&mut self, expr: &Expr, env: &ScanEnv, field_chain: &[String]) {
        match expr {
            Expr::Name(name, _) => {
                if let Some(binding) = env.resolve(name) {
                    if !binding.inside_root
                        && !binding.is_const
                        && !field_shadows_name(field_chain, name, self.classes)
                    {
                        self.add_free_sym(FreeVarSym {
                            origin: binding.origin,
                            name: binding.name,
                            ty: binding.ty,
                        });
                    }
                }
            }
            Expr::Field { receiver, .. } => self.scan_expr(receiver, env, field_chain),
            Expr::Call { callee, args, .. } => {
                match callee.as_ref() {
                    Expr::Name(..) => {}
                    other => self.scan_expr(other, env, field_chain),
                }
                for arg in args {
                    self.scan_expr(arg, env, field_chain);
                }
            }
            Expr::New {
                receiver,
                type_name,
                args,
                ..
            } => {
                self.add_class_freevars(type_name);
                if let Some(receiver) = receiver {
                    self.scan_expr(receiver, env, field_chain);
                }
                for arg in args {
                    self.scan_expr(arg, env, field_chain);
                }
            }
            Expr::NewArray { dims, init, .. } => {
                for dim in dims.iter().flatten() {
                    self.scan_expr(dim, env, field_chain);
                }
                if let Some(init) = init {
                    for item in init {
                        self.scan_expr(item, env, field_chain);
                    }
                }
            }
            Expr::ArrayAccess { array, index, .. } => {
                self.scan_expr(array, env, field_chain);
                self.scan_expr(index, env, field_chain);
            }
            Expr::ArrayInit { elements, .. } => {
                for element in elements {
                    self.scan_expr(element, env, field_chain);
                }
            }
            Expr::Instanceof { value, .. } => self.scan_expr(value, env, field_chain),
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.scan_expr(expr, env, field_chain)
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_expr(lhs, env, field_chain);
                self.scan_expr(rhs, env, field_chain);
            }
            Expr::Assign { lhs, rhs, .. } => {
                self.scan_expr(lhs, env, field_chain);
                self.scan_expr(rhs, env, field_chain);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr(cond, env, field_chain);
                self.scan_expr(then_expr, env, field_chain);
                self.scan_expr(else_expr, env, field_chain);
            }
            Expr::SuperQualifier(qualifier, _) => self.scan_expr(qualifier, env, field_chain),
            _ => {}
        }
    }
}
