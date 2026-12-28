use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn cond_const_result(&self, expr: &Expr) -> Option<bool> {
        if let Some(value) = self.eval_const_int(expr) {
            return Some(value != 0);
        }
        match expr {
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => self.cond_const_result(inner).map(|value| !value),
            Expr::Binary {
                op: BinOp::OrOr,
                lhs,
                rhs,
                ..
            } => match self.cond_const_result(lhs) {
                Some(true) => Some(true),
                Some(false) => self.cond_const_result(rhs),
                None => match self.cond_const_result(rhs) {
                    Some(true) => Some(true),
                    _ => None,
                },
            },
            Expr::Binary {
                op: BinOp::AndAnd,
                lhs,
                rhs,
                ..
            } => match self.cond_const_result(lhs) {
                Some(false) => Some(false),
                Some(true) => self.cond_const_result(rhs),
                None => match self.cond_const_result(rhs) {
                    Some(false) => Some(false),
                    _ => None,
                },
            },
            _ => None,
        }
    }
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
                if let Some(cond_value) = self.cond_const_result(cond) {
                    let after_cond = self.new_label();
                    if cond_value {
                        self.emit_cond_true(cond, after_cond);
                    } else {
                        self.emit_cond_false(cond, after_cond);
                    }
                    self.place_label(after_cond);
                    if self.reachable {
                        if cond_value {
                            self.emit_cond_true(then_expr, target);
                        } else {
                            self.emit_cond_true(else_expr, target);
                        }
                    }
                    return;
                }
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
