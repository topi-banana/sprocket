use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_name_assignment(
        &mut self,
        op: AssignOp,
        lhs: &Expr,
        name: &str,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        if let Some((slot, ty)) = self.active_local(name) {
            if op == AssignOp::Assign {
                if void_context {
                    self.emit_expr_as(rhs, &ty);
                    self.emit_store(&ty, slot);
                } else {
                    self.emit_expr_as(rhs, &ty);
                    self.stack_dup_value(ty.is_wide());
                    self.emit_store(&ty, slot);
                }
                return ty;
            }
            if op == AssignOp::AddAssign && (is_string(&ty) || is_string(&self.expr_type(rhs))) {
                self.emit_load(&ty, slot);
                self.emit_string_concat_with_lhs(lhs, rhs, &ty);
                if !void_context {
                    self.stack_dup_value(false);
                }
                self.emit_store(&ty, slot);
                return ty;
            }
            if let Expr::IntLit(value, _) = rhs
                && ty == JType::Int
                && op != AssignOp::Assign
            {
                // javac uses iinc/iinc_w only for int +=/-= constant.
                if matches!(op, AssignOp::AddAssign | AssignOp::SubAssign) {
                    let delta = if op == AssignOp::AddAssign {
                        *value
                    } else {
                        value.wrapping_neg()
                    };
                    if (-32768..=32767).contains(&delta)
                        && (slot > 255 || !(-128..=127).contains(&delta))
                    {
                        if !void_context {
                            self.emit_load(&ty, slot);
                        }
                        self.emit_op(0xc4);
                        self.flush_line();
                        self.code.push(0x84);
                        self.code.extend_from_slice(&slot.to_be_bytes());
                        self.code.extend_from_slice(&(delta as i16).to_be_bytes());
                        if !void_context {
                            self.emit_load(&ty, slot);
                        }
                        return ty;
                    }
                    if (-128..=127).contains(&delta) {
                        if !void_context {
                            self.emit_load(&ty, slot);
                        }
                        self.emit_u1(0x84, slot as u8);
                        self.code.push(delta as i8 as u8);
                        if !void_context {
                            self.emit_load(&ty, slot);
                        }
                        return ty;
                    }
                }
            }
            self.emit_load(&ty, slot);
            self.emit_compound_operation(op, &ty, rhs);
            if void_context {
                self.emit_store(&ty, slot);
            } else {
                self.stack_dup_value(ty.is_wide());
                self.emit_store(&ty, slot);
            }
            return ty;
        }
        if let Some((field, chain)) = self.lookup_field_chain(name) {
            let owner = if chain.is_empty() {
                self.class.internal_name.clone()
            } else {
                field.owner.clone()
            };
            let semantic_ty = if chain.is_empty() {
                self.semantic_field_type(None, &field)
            } else {
                self.semantic_field_type(Some(&Expr::This(0)), &field)
            };
            if op == AssignOp::AddAssign
                && (is_string(&semantic_ty) || is_string(&self.expr_type(rhs)))
            {
                let index = self
                    .pool
                    .fieldref(&owner, &field.name, &field.ty.descriptor());
                if field.flags & ACC_STATIC != 0 {
                    self.emit_u2(0xb2, index);
                    self.push_stack(VType::from_jtype(&field.ty));
                    self.emit_string_concat_with_lhs(lhs, rhs, &semantic_ty);
                    if !void_context {
                        self.stack_dup_value(false);
                    }
                    self.emit_u2(0xb3, index);
                    self.pop_stack();
                } else {
                    let reload = self.expr_assigns_same_field(rhs, &field);
                    if chain.is_empty() {
                        self.emit_op(0x2a);
                        self.push_stack(self.current_this_vtype());
                        if reload {
                            self.emit_op(0x2a);
                            self.push_stack(self.current_this_vtype());
                        } else {
                            self.stack_dup_value(false);
                        }
                    } else {
                        let _ = self.emit_load_this_at_chain(&chain);
                        if reload {
                            let _ = self.emit_load_this_at_chain(&chain);
                        } else {
                            self.stack_dup_value(false);
                        }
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
            return self.emit_field_assignment_chain(field, owner, &chain, op, rhs, void_context);
        }
        JType::Int
    }
}
