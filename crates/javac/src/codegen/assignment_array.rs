use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_array_assignment(
        &mut self,
        op: AssignOp,
        array: &Expr,
        index: &Expr,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        let array_ty = self.expr_type(array);
        let element = match &array_ty {
            JType::Array(element) => element.as_ref().clone(),
            _ => JType::Object("java/lang/Object".into()),
        };
        if op == AssignOp::Assign {
            self.emit_expr(array);
            self.emit_expr_as(index, &JType::Int);
            self.emit_expr_as(rhs, &element);
            if !void_context {
                self.stack_dup_array_value(element.is_wide());
            }
            for _ in 0..3 {
                self.pop_stack();
            }
            self.emit_op(array_store_opcode(&element));
            return element;
        }
        if element.is_reference() && unboxed_type(&element).is_some() {
            self.push_scope();
            let array_slot = self.allocate_slot(1);
            let start = self.code.len() as u32;
            self.declare_local("", array_ty.clone(), array_slot, start);
            self.emit_expr(array);
            self.emit_store(&array_ty, array_slot);
            let index_const = self.eval_const_int(index).is_some();
            let index_slot = if index_const {
                None
            } else {
                let slot = self.allocate_slot(1);
                let start = self.code.len() as u32;
                self.declare_local("", JType::Int, slot, start);
                self.emit_expr_as(index, &JType::Int);
                self.emit_store(&JType::Int, slot);
                Some(slot)
            };
            self.emit_load(&array_ty, array_slot);
            if let Some(slot) = index_slot {
                self.emit_load(&JType::Int, slot);
            } else {
                self.emit_expr_as(index, &JType::Int);
            }
            self.emit_load(&array_ty, array_slot);
            if let Some(slot) = index_slot {
                self.emit_load(&JType::Int, slot);
            } else {
                self.emit_expr_as(index, &JType::Int);
            }
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_load_opcode(&element));
            self.push_stack(VType::from_jtype(&element));
            self.emit_compound_operation(op, &element, rhs);
            self.stack_dup_array_value(false);
            self.pop_stack();
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_store_opcode(&element));
            if void_context {
                self.pop_stack();
                self.emit_op(0x57);
            }
            self.pop_scope();
            return element;
        }
        self.emit_expr(array);
        self.emit_expr_as(index, &JType::Int);
        self.emit_op(0x5c);
        let idx_v = self.stack.last().cloned().unwrap_or(VType::Top);
        let arr_v = self
            .stack
            .get(self.stack.len().saturating_sub(2))
            .cloned()
            .unwrap_or(VType::Top);
        self.push_stack(arr_v);
        self.push_stack(idx_v);
        self.emit_op(array_load_opcode(&element));
        self.pop_stack();
        self.pop_stack();
        self.push_stack(VType::from_jtype(&element));
        self.emit_compound_operation(op, &element, rhs);
        if !void_context {
            self.stack_dup_array_value(element.is_wide());
        }
        self.pop_stack();
        self.pop_stack();
        self.pop_stack();
        self.emit_op(array_store_opcode(&element));
        element
    }
}
