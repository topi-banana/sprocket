use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_compound_operation(
        &mut self,
        op: AssignOp,
        lhs_ty: &JType,
        rhs: &Expr,
    ) -> JType {
        let bin = assign_to_binop(op);
        if matches!(bin, BinOp::Shl | BinOp::Shr | BinOp::Ushr) {
            let lhs_prim = if lhs_ty.is_reference() {
                unboxed_type(lhs_ty).unwrap_or_else(|| lhs_ty.clone())
            } else {
                lhs_ty.clone()
            };
            let operand_ty = if lhs_prim == JType::Long {
                JType::Long
            } else {
                JType::Int
            };
            if lhs_ty != &operand_ty {
                self.convert_stack(lhs_ty, &operand_ty);
            }
            self.emit_expr_as(rhs, &JType::Int);
            self.pop_stack();
            self.pop_stack();
            let opcode = match (bin, &operand_ty) {
                (BinOp::Shl, JType::Long) => 0x79,
                (BinOp::Shr, JType::Long) => 0x7b,
                (BinOp::Ushr, JType::Long) => 0x7d,
                (BinOp::Shl, _) => 0x78,
                (BinOp::Shr, _) => 0x7a,
                (BinOp::Ushr, _) => 0x7c,
                _ => 0x78,
            };
            self.emit_op(opcode);
            self.push_stack(VType::from_jtype(&operand_ty));
            if lhs_ty != &operand_ty {
                self.emit_cast_conversion(&operand_ty, lhs_ty);
            }
            return lhs_ty.clone();
        }
        let lhs_prim = if lhs_ty.is_reference() {
            unboxed_type(lhs_ty).unwrap_or_else(|| lhs_ty.clone())
        } else {
            lhs_ty.clone()
        };
        let rhs_ty = self.expr_type(rhs);
        let rhs_prim = if rhs_ty.is_reference() {
            unboxed_type(&rhs_ty).unwrap_or(rhs_ty.clone())
        } else {
            rhs_ty.clone()
        };
        let operand_ty = if lhs_prim == JType::Boolean && rhs_prim == JType::Boolean {
            JType::Int
        } else {
            numeric_promote(&lhs_prim, &rhs_prim)
        };
        if lhs_ty != &operand_ty {
            self.convert_stack(lhs_ty, &operand_ty);
        }
        self.emit_expr_as(rhs, &operand_ty);
        self.emit_binary_opcode_for_type(bin, &operand_ty);
        if lhs_ty != &operand_ty {
            self.emit_cast_conversion(&operand_ty, lhs_ty);
        }
        lhs_ty.clone()
    }
    pub(crate) fn stack_dup_value(&mut self, wide: bool) {
        let top = self.stack.last().cloned().unwrap_or(VType::Top);
        self.emit_op(if wide { 0x5c } else { 0x59 });
        self.push_stack(top);
    }
    pub(crate) fn stack_dup_x1_value(&mut self, wide: bool) {
        let value = self.pop_stack();
        let receiver = self.pop_stack();
        self.emit_op(if wide { 0x5d } else { 0x5a });
        self.push_stack(value.clone());
        self.push_stack(receiver);
        self.push_stack(value);
    }
    pub(crate) fn stack_dup_array_value(&mut self, wide: bool) {
        let value = self.pop_stack();
        let index = self.pop_stack();
        let array = self.pop_stack();
        self.emit_op(if wide { 0x5e } else { 0x5b });
        self.push_stack(value.clone());
        self.push_stack(array);
        self.push_stack(index);
        self.push_stack(value);
    }
    pub(crate) fn emit_binary_opcode_for_type(&mut self, op: BinOp, ty: &JType) {
        let promoted = if ty.is_int_like() {
            JType::Int
        } else {
            ty.clone()
        };
        self.pop_stack();
        self.pop_stack();
        let opcode = binary_opcode(op, &promoted);
        self.emit_op(opcode);
        self.push_stack(VType::from_jtype(&promoted));
    }
}
