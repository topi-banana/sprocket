use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_compare_branch(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        op: BinOp,
        jump_on_true: bool,
        target: usize,
    ) {
        let lhs_ty = self.expr_type(lhs);
        let rhs_ty = self.expr_type(rhs);
        // Reference equality / null checks.
        let lhs_ref = lhs_ty.is_reference();
        let rhs_ref = rhs_ty.is_reference();
        if matches!(op, BinOp::Eq | BinOp::Ne)
            && ((lhs_ref && rhs_ref)
                || (lhs_ref && matches!(rhs, Expr::NullLit(_)))
                || (rhs_ref && matches!(lhs, Expr::NullLit(_))))
        {
            if matches!(rhs, Expr::NullLit(_)) || matches!(lhs, Expr::NullLit(_)) {
                let (value, is_lhs_null) = if matches!(rhs, Expr::NullLit(_)) {
                    (lhs, false)
                } else {
                    (rhs, true)
                };
                let _ = is_lhs_null;
                let saved_raw = self.raw_field_access;
                if self.concat_part_type(value).1 {
                    self.raw_field_access = true;
                }
                self.emit_expr(value);
                self.raw_field_access = saved_raw;
                self.pop_stack();
                let true_opcode = if op == BinOp::Eq { 0xc6 } else { 0xc7 }; // ifnull / ifnonnull
                let false_opcode = if op == BinOp::Eq { 0xc7 } else { 0xc6 };
                let opcode = if jump_on_true {
                    true_opcode
                } else {
                    false_opcode
                };
                self.emit_branch(opcode, target);
                return;
            }
            let saved_raw = self.raw_field_access;
            if self.concat_part_type(lhs).1 {
                self.raw_field_access = true;
            }
            self.emit_expr(lhs);
            self.raw_field_access = saved_raw;
            if self.concat_part_type(rhs).1 {
                self.raw_field_access = true;
            }
            self.emit_expr(rhs);
            self.raw_field_access = saved_raw;
            self.pop_stack();
            self.pop_stack();
            let opcode = match (op, jump_on_true) {
                (BinOp::Eq, true) | (BinOp::Ne, false) => 0xa5, // if_acmpeq
                _ => 0xa6,                                      // if_acmpne
            };
            self.emit_branch(opcode, target);
            return;
        }
        let lhs_num = if lhs_ty.is_reference() {
            unboxed_type(&lhs_ty).unwrap_or_else(|| lhs_ty.clone())
        } else {
            lhs_ty.clone()
        };
        let rhs_num = if rhs_ty.is_reference() {
            unboxed_type(&rhs_ty).unwrap_or_else(|| rhs_ty.clone())
        } else {
            rhs_ty.clone()
        };
        let operand_ty = numeric_promote(&lhs_num, &rhs_num);
        if matches!(operand_ty, JType::Long | JType::Float | JType::Double) {
            self.emit_expr_as(lhs, &operand_ty);
            self.emit_expr_as(rhs, &operand_ty);
            self.pop_stack();
            self.pop_stack();
            let compare_opcode = match (&operand_ty, op) {
                (JType::Long, _) => 0x94,                       // lcmp
                (JType::Float, BinOp::Lt | BinOp::Le) => 0x96,  // fcmpg
                (JType::Float, _) => 0x95,                      // fcmpl
                (JType::Double, BinOp::Lt | BinOp::Le) => 0x98, // dcmpg
                (JType::Double, _) => 0x97,                     // dcmpl
                _ => 0x94,
            };
            self.emit_op(compare_opcode);
            self.push_stack(VType::Int);
            self.pop_stack();
            let branch_opcode = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch_opcode, target);
            return;
        }
        // int-like comparison.
        let lhs_zero = matches!(lhs, Expr::IntLit(0, _));
        let rhs_zero = matches!(rhs, Expr::IntLit(0, _));
        if lhs_zero && !rhs_zero {
            self.emit_expr_as(rhs, &operand_ty);
            self.pop_stack();
            let swapped = swap_comparison(op);
            let branch = single_branch_opcode(swapped, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        if rhs_zero && !lhs_zero {
            self.emit_expr_as(lhs, &operand_ty);
            self.pop_stack();
            let branch = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        self.emit_expr_as(lhs, &operand_ty);
        self.emit_expr_as(rhs, &operand_ty);
        self.pop_stack();
        self.pop_stack();
        let opcode = match (op, jump_on_true) {
            (BinOp::Eq, true) | (BinOp::Ne, false) => 0x9f,
            (BinOp::Ne, true) | (BinOp::Eq, false) => 0xa0,
            (BinOp::Lt, true) | (BinOp::Ge, false) => 0xa1,
            (BinOp::Ge, true) | (BinOp::Lt, false) => 0xa2,
            (BinOp::Gt, true) | (BinOp::Le, false) => 0xa3,
            (BinOp::Le, true) | (BinOp::Gt, false) => 0xa4,
            _ => 0x9f,
        };
        self.emit_branch(opcode, target);
    }
}
