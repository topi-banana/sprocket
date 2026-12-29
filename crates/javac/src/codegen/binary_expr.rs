use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_binary_expr(&mut self, expr: &Expr) -> JType {
        if let Expr::Binary { op, lhs, rhs, .. } = expr
            && *op == BinOp::Add
            && (is_string(&self.expr_type(lhs)) || is_string(&self.expr_type(rhs)))
        {
            return self.emit_string_concat(lhs, rhs);
        }
        if let Expr::Binary { op, lhs, rhs, .. } = expr {
            if matches!(op, BinOp::AndAnd | BinOp::OrOr)
                && self.expr_type(lhs) == JType::Boolean
                && let Some(value) = self.eval_const_int(lhs)
            {
                let short_circuit = if *op == BinOp::AndAnd {
                    value == 0
                } else {
                    value != 0
                };
                if short_circuit {
                    self.emit_op(if value != 0 { 0x04 } else { 0x03 });
                    self.push_stack(VType::Int);
                    return JType::Boolean;
                }
                self.emit_expr(rhs);
                return JType::Boolean;
            }
            match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::AndAnd
                | BinOp::OrOr => {
                    let false_label = self.new_label();
                    let end_label = self.new_label();
                    self.emit_cond_false(expr, false_label);
                    self.emit_op(0x04);
                    self.push_stack(VType::Int);
                    self.emit_goto(end_label);
                    self.place_label(false_label);
                    self.emit_op(0x03);
                    self.push_stack(VType::Int);
                    self.place_label(end_label);
                    return JType::Boolean;
                }
                _ => {}
            }
            let result_ty = self.expr_type(expr);
            if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Ushr) {
                let lhs_ty = self.expr_type(lhs);
                let lhs_operand = if lhs_ty.is_reference() {
                    unboxed_type(&lhs_ty).unwrap_or(lhs_ty)
                } else {
                    lhs_ty
                };
                let result_ty = if lhs_operand == JType::Long {
                    JType::Long
                } else {
                    JType::Int
                };
                self.emit_expr_as(lhs, &result_ty);
                let _rhs_ty = self.expr_type(rhs);
                self.emit_expr_as(rhs, &JType::Int);
                // Shift amount is int; stack top is int.
                self.pop_stack(); // shift amount
                let lhs_stack = self.pop_stack();
                let opcode = match (op, &result_ty) {
                    (BinOp::Shl, JType::Long) => 0x79,
                    (BinOp::Shr, JType::Long) => 0x7b,
                    (BinOp::Ushr, JType::Long) => 0x7d,
                    (BinOp::Shl, _) => 0x78,
                    (BinOp::Shr, _) => 0x7a,
                    (BinOp::Ushr, _) => 0x7c,
                    _ => unreachable!(),
                };
                let _ = lhs_stack;
                self.emit_op(opcode);
                self.push_stack(VType::from_jtype(&result_ty));
                return result_ty;
            }
            let left_ty = self.expr_type(lhs);
            let right_ty = self.expr_type(rhs);
            if matches!(op, BinOp::And | BinOp::Or | BinOp::Xor)
                && left_ty == JType::Boolean
                && right_ty == JType::Boolean
            {
                self.emit_expr(lhs);
                self.emit_expr(rhs);
                self.pop_stack();
                self.pop_stack();
                let opcode = match op {
                    BinOp::And => 0x7e,
                    BinOp::Or => 0x80,
                    BinOp::Xor => 0x82,
                    _ => unreachable!(),
                };
                self.emit_op(opcode);
                self.push_stack(VType::Int);
                return JType::Boolean;
            }
            self.emit_expr_as(lhs, &result_ty);
            self.emit_expr_as(rhs, &result_ty);
            self.pop_stack();
            self.pop_stack();
            let opcode = binary_opcode(*op, &result_ty);
            self.emit_op(opcode);
            self.push_stack(VType::from_jtype(&result_ty));
            return result_ty;
        }
        JType::Int
    }
}
