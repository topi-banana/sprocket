use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_cond_true(&mut self, expr: &Expr, target: usize) {
        if let Some(value) = self.eval_const_int(expr) {
            if value != 0 {
                self.emit_goto(target);
            }
            return;
        }
        match expr {
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let then_const = self.eval_const_int(then_expr);
                let else_const = self.eval_const_int(else_expr);
                match (then_const, else_const) {
                    (Some(0), Some(0)) => {}
                    (Some(0), Some(_)) => {
                        self.emit_cond_false(cond, target);
                    }
                    (Some(_), Some(0)) => {
                        self.emit_cond_true(cond, target);
                    }
                    (Some(_), Some(_)) => {
                        self.emit_goto(target);
                    }
                    (Some(_), None) => {
                        self.emit_cond_true(cond, target);
                        if self.reachable {
                            self.emit_cond_true(else_expr, target);
                        }
                    }
                    (None, Some(0)) => {
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, end_label);
                        if self.reachable {
                            self.emit_cond_true(then_expr, target);
                        }
                        self.place_label(end_label);
                    }
                    (None, Some(_)) => {
                        self.emit_cond_false(cond, target);
                        if self.reachable {
                            self.emit_cond_true(then_expr, target);
                        }
                    }
                    (None, None) => {
                        let else_label = self.new_label();
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, else_label);
                        if self.reachable {
                            self.emit_cond_true(then_expr, target);
                        }
                        if self.reachable {
                            self.emit_goto(end_label);
                        }
                        self.place_label(else_label);
                        self.emit_cond_true(else_expr, target);
                        self.place_label(end_label);
                    }
                }
                return;
            }
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    let skip = self.new_label();
                    self.emit_cond_false(lhs, skip);
                    if self.reachable {
                        self.emit_cond_true(rhs, target);
                    }
                    self.place_label(skip);
                    return;
                }
                BinOp::OrOr => {
                    self.emit_cond_true(lhs, target);
                    if self.reachable {
                        self.emit_cond_true(rhs, target);
                    }
                    return;
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, true, target);
                    return;
                }
                _ => {}
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => {
                self.emit_cond_false(inner, target);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        self.convert_stack(&ty, &JType::Boolean);
        self.pop_stack();
        self.emit_branch(0x9a, target); // ifne
    }
}
