use super::*;

impl<'a> OuterNeedScanner<'a> {
    pub(crate) fn scan_expr(&mut self, expr: &Expr, region: &OuterRegion) {
        match expr {
            Expr::Name(name, _) => self.name_needs_outer(region, name, false),
            Expr::QualifiedThis(name, _) => {
                if let Some(target) =
                    resolve_outer_target(&self.classes[region.class_idx], name, self.classes)
                {
                    self.mark_chain(region.class_idx, &target, region.is_ctor, false);
                }
            }
            Expr::QualifiedSuper(name, _) => {
                if let Some(target) =
                    resolve_outer_target(&self.classes[region.class_idx], name, self.classes)
                {
                    let class = &self.classes[region.class_idx];
                    let direct_interface = class.interfaces.iter().any(|i| i == &target);
                    if !direct_interface {
                        self.mark_chain(region.class_idx, &target, region.is_ctor, false);
                    }
                }
            }
            Expr::SuperQualifier(qualifier, _) => self.scan_expr(qualifier, region),
            Expr::Field { receiver, .. } => self.scan_expr(receiver, region),
            Expr::Call { callee, args, .. } => {
                match callee.as_ref() {
                    Expr::Name(name, _) => self.name_needs_outer(region, name, true),
                    Expr::This(_) | Expr::Super(_) => {}
                    other => self.scan_expr(other, region),
                }
                for arg in args {
                    self.scan_expr(arg, region);
                }
            }
            Expr::New {
                receiver,
                type_name,
                args,
                ..
            } => {
                if let Some(receiver) = receiver {
                    self.scan_expr(receiver, region);
                } else if let Some(target_idx) = self
                    .classes
                    .iter()
                    .position(|candidate| candidate.internal_name == *type_name)
                {
                    let target_class = &self.classes[target_idx];
                    if target_class.outer_field.is_some()
                        && let Some(outer) = target_class.outer.clone()
                        && outer != self.classes[region.class_idx].internal_name
                    {
                        let is_local = target_class.is_local;
                        let uses_this = !is_local
                            && is_subtype(
                                &JType::Object(
                                    self.classes[region.class_idx].internal_name.clone(),
                                ),
                                &JType::Object(outer.clone()),
                                self.classes,
                            );
                        if !uses_this {
                            self.mark_chain(region.class_idx, &outer, region.is_ctor, !is_local);
                        }
                    }
                }
                for arg in args {
                    self.scan_expr(arg, region);
                }
            }
            Expr::NewArray { dims, init, .. } => {
                for dim in dims.iter().flatten() {
                    self.scan_expr(dim, region);
                }
                if let Some(init) = init {
                    for item in init {
                        self.scan_expr(item, region);
                    }
                }
            }
            Expr::ArrayAccess { array, index, .. } => {
                self.scan_expr(array, region);
                self.scan_expr(index, region);
            }
            Expr::ArrayInit { elements, .. } => {
                for element in elements {
                    self.scan_expr(element, region);
                }
            }
            Expr::Instanceof { value, .. } => self.scan_expr(value, region),
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => self.scan_expr(expr, region),
            Expr::Binary { lhs, rhs, .. } => {
                self.scan_expr(lhs, region);
                self.scan_expr(rhs, region);
            }
            Expr::Assign { lhs, rhs, .. } => {
                self.scan_expr(lhs, region);
                self.scan_expr(rhs, region);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.scan_expr(cond, region);
                self.scan_expr(then_expr, region);
                self.scan_expr(else_expr, region);
            }
            Expr::This(_)
            | Expr::Super(_)
            | Expr::IntLit(..)
            | Expr::LongLit(..)
            | Expr::FloatLit(..)
            | Expr::DoubleLit(..)
            | Expr::CharLit(..)
            | Expr::BoolLit(..)
            | Expr::StringLit(..)
            | Expr::NullLit(_)
            | Expr::ClassLit { .. } => {}
        }
    }

    pub(crate) fn scan_block(&mut self, block: &Block, region: &OuterRegion) {
        for statement in &block.statements {
            self.scan_stmt(statement, region);
        }
    }

    pub(crate) fn scan_stmt(&mut self, statement: &Stmt, region: &OuterRegion) {
        match statement {
            Stmt::Block(block) => self.scan_block(block, region),
            Stmt::LocalVar { declarations, .. } => {
                for declaration in declarations {
                    if let Some(init) = &declaration.init {
                        self.scan_expr(init, region);
                    }
                }
            }
            Stmt::Expr { expr, .. } => self.scan_expr(expr, region),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.scan_expr(value, region);
                }
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.scan_expr(cond, region);
                self.scan_stmt(then_branch, region);
                if let Some(else_branch) = else_branch {
                    self.scan_stmt(else_branch, region);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.scan_expr(cond, region);
                self.scan_stmt(body, region);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.scan_stmt(body, region);
                self.scan_expr(cond, region);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                for statement in init {
                    self.scan_stmt(statement, region);
                }
                if let Some(cond) = cond {
                    self.scan_expr(cond, region);
                }
                for expr in update {
                    self.scan_expr(expr, region);
                }
                self.scan_stmt(body, region);
            }
            Stmt::EnhancedFor { iterable, body, .. } => {
                self.scan_expr(iterable, region);
                self.scan_stmt(body, region);
            }
            Stmt::Throw { value, .. } => self.scan_expr(value, region),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                ..
            } => {
                for resource in resources {
                    if let Some(init) = &resource.init {
                        self.scan_expr(init, region);
                    }
                }
                self.scan_block(body, region);
                for catch in catches {
                    self.scan_block(&catch.body, region);
                }
                if let Some(finally) = finally {
                    self.scan_block(finally, region);
                }
            }
            Stmt::Switch {
                selector, cases, ..
            } => {
                self.scan_expr(selector, region);
                for case in cases {
                    for label in case.labels.iter().flatten() {
                        self.scan_expr(label, region);
                    }
                    for statement in &case.statements {
                        self.scan_stmt(statement, region);
                    }
                }
            }
            Stmt::Assert { cond, message, .. } => {
                self.scan_expr(cond, region);
                if let Some(message) = message {
                    self.scan_expr(message, region);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Empty(_) => {}
        }
    }
}
