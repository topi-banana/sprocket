use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_cond_false(&mut self, expr: &Expr, target: usize) {
        if let Some(value) = self.eval_const_int(expr) {
            if value == 0 {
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
                            self.emit_cond_false(then_expr, target);
                        } else {
                            self.emit_cond_false(else_expr, target);
                        }
                    }
                    return;
                }
                let then_const = self.eval_const_int(then_expr);
                let else_const = self.eval_const_int(else_expr);
                match (then_const, else_const) {
                    (Some(0), Some(0)) => {
                        self.emit_goto(target);
                    }
                    (Some(0), Some(_)) => {
                        self.emit_cond_true(cond, target);
                    }
                    (Some(_), Some(0)) => {
                        self.emit_cond_false(cond, target);
                    }
                    (Some(_), Some(_)) => {}
                    (None, Some(0)) => {
                        self.emit_cond_false(cond, target);
                        if self.reachable {
                            self.emit_cond_false(then_expr, target);
                        }
                    }
                    (Some(0), None) => {
                        self.emit_cond_true(cond, target);
                        if self.reachable {
                            self.emit_cond_false(else_expr, target);
                        }
                    }
                    (Some(_), None) => {
                        let eval_else = self.new_label();
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, eval_else);
                        if self.reachable {
                            self.emit_goto(end_label);
                        }
                        self.place_label(eval_else);
                        self.emit_cond_false(else_expr, target);
                        self.place_label(end_label);
                    }
                    (None, Some(_)) => {
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, end_label);
                        if self.reachable {
                            self.emit_cond_false(then_expr, target);
                        }
                        self.place_label(end_label);
                    }
                    (None, None) => {
                        let else_label = self.new_label();
                        let end_label = self.new_label();
                        self.emit_cond_false(cond, else_label);
                        if self.reachable {
                            self.emit_cond_false(then_expr, target);
                        }
                        if self.reachable {
                            self.emit_goto(end_label);
                        }
                        self.place_label(else_label);
                        self.emit_cond_false(else_expr, target);
                        self.place_label(end_label);
                    }
                }
                return;
            }
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    self.emit_cond_false(lhs, target);
                    if self.reachable {
                        self.emit_cond_false(rhs, target);
                    }
                    return;
                }
                BinOp::OrOr => {
                    let skip_rhs = self.new_label();
                    self.emit_cond_true(lhs, skip_rhs);
                    if self.reachable {
                        self.emit_cond_false(rhs, target);
                    }
                    self.place_label(skip_rhs);
                    return;
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, false, target);
                    return;
                }
                _ => {}
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => {
                self.emit_cond_true(inner, target);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        self.convert_stack(&ty, &JType::Boolean);
        self.pop_stack();
        self.emit_branch(0x99, target); // ifeq
    }
}
