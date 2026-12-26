use super::*;

impl<'a> MethodGen<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emit_field_assign_expr(
        &mut self,
        op: AssignOp,
        lhs: &Expr,
        receiver: &Expr,
        name: &str,
        site_id: &u32,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        if let Expr::QualifiedSuper(target_name, _) = receiver
            && self.qualified_super_parts(target_name).is_some()
        {
            if let Some(accessor) = self
                .program
                .qualified_super_accessors
                .get(site_id)
                .and_then(|list| list.first())
                .cloned()
            {
                if accessor.has_receiver {
                    self.emit_expr(receiver);
                } else {
                    self.emit_expr(receiver);
                    self.pop_stack();
                    self.emit_op(0x57);
                }
                let param_index = usize::from(accessor.has_receiver);
                if let Some(extra_ty) = accessor.params.get(param_index) {
                    self.emit_expr_as(rhs, extra_ty);
                } else {
                    self.emit_expr(rhs);
                }
                let methodref =
                    self.pool
                        .methodref(&accessor.acc_owner, &accessor.name, &accessor.descriptor);
                for _ in 0..(param_index + 1) {
                    self.pop_stack();
                }
                self.emit_u2(0xb8, methodref);
                if accessor.return_ty != JType::Void {
                    self.push_stack(VType::from_jtype(&accessor.return_ty));
                }
                if void_context && accessor.return_ty != JType::Void {
                    if accessor.return_ty.is_wide() {
                        self.emit_op(0x58);
                    } else {
                        self.emit_op(0x57);
                    }
                    self.pop_stack();
                }
                return accessor.return_ty;
            }
        }
        if let Some(field) = self.resolve_field_expr(receiver, name) {
            let owner = self.field_site_owner(receiver, &field);
            let semantic_ty = self.semantic_field_type(Some(receiver), &field);
            if op == AssignOp::AddAssign
                && (is_string(&semantic_ty) || is_string(&self.expr_type(rhs)))
            {
                let index = self
                    .pool
                    .fieldref(&owner, &field.name, &field.ty.descriptor());
                if field.flags & ACC_STATIC != 0 {
                    if self.receiver_class_name(receiver).is_none() {
                        self.emit_expr_void(receiver);
                    }
                    self.emit_field_read_semantic(true, index, &field, &semantic_ty);
                    self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                    if !void_context {
                        self.stack_dup_value(false);
                    }
                    self.emit_u2(0xb3, index);
                    self.pop_stack();
                } else {
                    let reload = self.expr_assigns_same_field(rhs, &field);
                    self.emit_expr_typed(receiver);
                    if reload {
                        self.emit_expr_typed(receiver);
                    } else {
                        self.stack_dup_value(false);
                    }
                    self.pop_stack();
                    self.emit_u2(0xb4, index);
                    self.push_stack(VType::from_jtype(&field.ty));
                    self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                    if !void_context {
                        self.stack_dup_x1_value(false);
                    }
                    self.emit_u2(0xb5, index);
                    self.pop_stack();
                    self.pop_stack();
                }
                return semantic_ty;
            }
            if field.flags & ACC_STATIC != 0 {
                if self.receiver_class_name(receiver).is_none() {
                    self.emit_expr_void(receiver);
                }
                return self.emit_field_assignment(field, owner, op, rhs, void_context);
            }
            if op == AssignOp::Assign {
                let descriptor = field.ty.descriptor();
                self.emit_expr_typed(receiver);
                self.emit_expr_as(rhs, &semantic_ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                if !void_context {
                    self.stack_dup_x1_value(semantic_ty.is_wide());
                }
                self.emit_u2(0xb5, index);
                self.pop_stack();
                self.pop_stack();
                return semantic_ty;
            }
            // Compound field assignment: receiver.field op= rhs
            let receiver_ty = self.expr_type(receiver);
            let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
            let spill_receiver = boxed && !Self::is_simple_field_receiver(receiver);
            let reload = boxed || self.expr_assigns_same_field(rhs, &field);
            let recv_slot = if spill_receiver {
                self.push_scope();
                let slot = self.allocate_slot(receiver_ty.slots());
                let start = self.code.len() as u32;
                self.declare_local("", receiver_ty.clone(), slot, start);
                self.emit_expr_as(receiver, &receiver_ty);
                self.emit_store(&receiver_ty, slot);
                Some(slot)
            } else {
                None
            };
            if let Some(slot) = recv_slot {
                self.emit_load(&receiver_ty, slot);
                self.emit_load(&receiver_ty, slot);
            } else {
                self.emit_expr_typed(receiver);
                if reload {
                    self.emit_expr_typed(receiver);
                } else {
                    self.stack_dup_value(false);
                }
            }
            self.pop_stack();
            let descriptor = field.ty.descriptor();
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            self.emit_field_read_semantic(false, index, &field, &semantic_ty);
            self.emit_compound_operation(op, &semantic_ty, rhs);
            if !void_context || recv_slot.is_some() {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
            if void_context && recv_slot.is_some() {
                self.pop_stack();
                self.emit_op(if semantic_ty.is_wide() { 0x58 } else { 0x57 });
            }
            if recv_slot.is_some() {
                self.pop_scope();
            }
            return semantic_ty;
        }
        JType::Int
    }
}
