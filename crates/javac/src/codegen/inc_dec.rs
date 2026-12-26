use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_inc_dec(&mut self, op: UnaryOp, expr: &Expr, void_context: bool) -> JType {
        let delta: i32 = if matches!(op, UnaryOp::PreDec | UnaryOp::PostDec) {
            -1
        } else {
            1
        };
        let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
        match expr {
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    if ty.is_reference() && unboxed_type(&ty).is_some() {
                        return self.emit_boxed_local_inc_dec(
                            slot,
                            &ty,
                            delta,
                            is_post,
                            void_context,
                        );
                    }
                    if ty.is_int_like() || ty == JType::Boolean {
                        if is_post && !void_context {
                            self.emit_load(&ty, slot);
                        }
                        self.emit_u1(0x84, slot as u8);
                        self.code.push(delta as i8 as u8);
                        if !is_post && !void_context {
                            self.emit_load(&ty, slot);
                        }
                        return ty;
                    }
                    if is_post {
                        let temp_slot = self.allocate_slot(ty.slots());
                        self.push_scope();
                        let start = self.code.len() as u32;
                        self.declare_local("", ty.clone(), temp_slot, start);
                        self.emit_load(&ty, slot);
                        self.emit_store(&ty, temp_slot);
                        self.emit_load(&ty, slot);
                        self.emit_inc_dec_value(&ty, delta);
                        self.emit_store(&ty, slot);
                        self.emit_load(&ty, temp_slot);
                        if void_context {
                            self.pop_stack();
                            self.emit_op(if ty.is_wide() { 0x58 } else { 0x57 });
                        }
                        self.pop_scope();
                        return ty;
                    }
                    self.emit_load(&ty, slot);
                    self.emit_inc_dec_value(&ty, delta);
                    if !void_context {
                        self.stack_dup_value(ty.is_wide());
                    }
                    self.emit_store(&ty, slot);
                    return ty;
                }
                if let Some((field, chain)) = self.lookup_field_chain(name) {
                    return self.emit_field_inc_dec(
                        &field,
                        None,
                        Some(&chain),
                        delta,
                        is_post,
                        void_context,
                    );
                }
                JType::Int
            }
            Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } => {
                if let Expr::QualifiedSuper(..) = receiver.as_ref()
                    && let Some(accessors) =
                        self.program.qualified_super_accessors.get(site_id).cloned()
                {
                    if accessors.len() >= 3 {
                        if let Some(field) = self.resolve_field_expr(receiver, name) {
                            let semantic_ty = self.semantic_field_type(Some(receiver), &field);
                            return self.emit_qualified_super_boxed_post_inc(
                                receiver,
                                &accessors,
                                &semantic_ty,
                                delta,
                                void_context,
                            );
                        }
                    } else if let Some(accessor) = accessors.first() {
                        if accessor.has_receiver {
                            self.emit_expr(receiver);
                            self.pop_stack();
                        } else {
                            self.emit_expr(receiver);
                            self.pop_stack();
                            self.emit_op(0x57);
                        }
                        let methodref = self.pool.methodref(
                            &accessor.acc_owner,
                            &accessor.name,
                            &accessor.descriptor,
                        );
                        self.emit_u2(0xb8, methodref);
                        if accessor.return_ty != JType::Void {
                            self.push_stack(VType::from_jtype(&accessor.return_ty));
                            if void_context {
                                if accessor.return_ty.is_wide() {
                                    self.emit_op(0x58);
                                } else {
                                    self.emit_op(0x57);
                                }
                                self.pop_stack();
                            }
                        }
                        return accessor.return_ty.clone();
                    }
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return self.emit_field_inc_dec(
                        &field,
                        Some(receiver.as_ref()),
                        None,
                        delta,
                        is_post,
                        void_context,
                    );
                }
                JType::Int
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                if element.is_reference() && unboxed_type(&element).is_some() {
                    self.push_scope();
                    let array_slot = self.allocate_slot(1);
                    let start = self.code.len() as u32;
                    self.declare_local("", array_ty.clone(), array_slot, start);
                    self.emit_expr(array);
                    self.emit_store(&array_ty, array_slot);
                    let index_slot = self.allocate_slot(1);
                    let start = self.code.len() as u32;
                    self.declare_local("", JType::Int, index_slot, start);
                    self.emit_expr_as(index, &JType::Int);
                    self.emit_store(&JType::Int, index_slot);
                    let old_slot = self.allocate_slot(element.slots());
                    let start = self.code.len() as u32;
                    self.declare_local("", element.clone(), old_slot, start);
                    self.emit_load(&array_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_load_opcode(&element));
                    self.push_stack(VType::from_jtype(&element));
                    self.emit_store(&element, old_slot);
                    self.emit_load(&array_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.emit_load(&array_ty, array_slot);
                    self.emit_load(&JType::Int, index_slot);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_load_opcode(&element));
                    self.push_stack(VType::from_jtype(&element));
                    self.emit_boxed_value_inc(&element, delta);
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_store_opcode(&element));
                    self.emit_load(&element, old_slot);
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
                if is_post && !void_context {
                    self.stack_dup_array_value(element.is_wide());
                }
                self.emit_inc_dec_value(&element, delta);
                if !is_post && !void_context {
                    self.stack_dup_array_value(element.is_wide());
                }
                self.pop_stack();
                self.pop_stack();
                self.pop_stack();
                self.emit_op(array_store_opcode(&element));
                element
            }
            _ => JType::Int,
        }
    }
}
