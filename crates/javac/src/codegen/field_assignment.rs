use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn expr_assigns_same_field(&self, expr: &Expr, field: &FieldInfo) -> bool {
        let same_lhs = |lhs: &Expr| -> bool {
            match lhs {
                Expr::Name(name, _) => {
                    if self.active_local(name).is_some() {
                        false
                    } else {
                        self.lookup_field_chain(name)
                            .is_some_and(|(f, _)| f.name == field.name && f.owner == field.owner)
                    }
                }
                Expr::Field { receiver, name, .. } => self
                    .resolve_field_expr(receiver, name)
                    .is_some_and(|f| f.name == field.name && f.owner == field.owner),
                _ => false,
            }
        };
        let walk = |expr: &Expr| -> bool { self.expr_assigns_same_field(expr, field) };
        match expr {
            Expr::Assign { lhs, rhs, .. } => same_lhs(lhs) || walk(lhs) || walk(rhs),
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => walk(expr),
            Expr::Binary { lhs, rhs, .. } => walk(lhs) || walk(rhs),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => walk(cond) || walk(then_expr) || walk(else_expr),
            Expr::Call { callee, args, .. } => walk(callee) || args.iter().any(walk),
            Expr::Field { receiver, .. } => walk(receiver),
            Expr::New { receiver, args, .. } => {
                receiver.as_deref().is_some_and(walk) || args.iter().any(walk)
            }
            Expr::NewArray { dims, init, .. } => {
                dims.iter().flatten().any(walk)
                    || init.as_ref().is_some_and(|items| items.iter().any(walk))
            }
            Expr::ArrayAccess { array, index, .. } => walk(array) || walk(index),
            Expr::ArrayInit { elements, .. } => elements.iter().any(walk),
            Expr::Instanceof { value, .. } => walk(value),
            _ => false,
        }
    }
    pub(crate) fn emit_field_assignment_chain(
        &mut self,
        field: FieldInfo,
        owner: String,
        chain: &[String],
        op: AssignOp,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        if chain.is_empty() {
            return self.emit_field_assignment(field, owner, op, rhs, void_context);
        }
        let descriptor = field.ty.descriptor();
        if field.flags & ACC_STATIC != 0 {
            return self.emit_field_assignment(field, owner, op, rhs, void_context);
        }
        let semantic_ty = self.semantic_field_type(Some(&Expr::This(0)), &field);
        if op == AssignOp::Assign {
            let _ = self.emit_load_this_at_chain(chain);
            self.emit_expr_as(rhs, &field.ty);
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            if !void_context {
                self.stack_dup_x1_value(field.ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
            return field.ty;
        } else {
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
            let reload = boxed || self.expr_assigns_same_field(rhs, &field);
            let _ = self.emit_load_this_at_chain(chain);
            if reload {
                let _ = self.emit_load_this_at_chain(chain);
            } else {
                self.stack_dup_value(false);
            }
            self.pop_stack();
            self.emit_field_read_semantic(false, index, &field, &semantic_ty);
            self.emit_compound_operation(op, &semantic_ty, rhs);
            if !void_context {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
        }
        semantic_ty
    }
    pub(crate) fn emit_field_assignment(
        &mut self,
        field: FieldInfo,
        owner: String,
        op: AssignOp,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        let semantic_ty = self.semantic_field_type(None, &field);
        if field.flags & ACC_STATIC != 0 {
            if op == AssignOp::Assign {
                self.emit_expr_as(rhs, &field.ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                if !void_context {
                    self.stack_dup_value(field.ty.is_wide());
                }
                self.emit_u2(0xb3, index);
                self.pop_stack();
                return field.ty;
            } else {
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.emit_field_read_semantic(true, index, &field, &semantic_ty);
                self.emit_compound_operation(op, &semantic_ty, rhs);
                if !void_context {
                    self.stack_dup_value(semantic_ty.is_wide());
                }
                self.emit_u2(0xb3, index);
                self.pop_stack();
            }
            return semantic_ty;
        }
        // Instance field via implicit this (Name expression).
        if op == AssignOp::Assign {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            self.emit_expr_as(rhs, &field.ty);
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            if !void_context {
                self.stack_dup_x1_value(field.ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
            return field.ty;
        } else {
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
            let reload = boxed || self.expr_assigns_same_field(rhs, &field);
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            if reload {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
            } else {
                self.stack_dup_value(false);
            }
            self.pop_stack();
            self.emit_field_read_semantic(false, index, &field, &semantic_ty);
            self.emit_compound_operation(op, &semantic_ty, rhs);
            if !void_context {
                self.stack_dup_x1_value(semantic_ty.is_wide());
            }
            self.emit_u2(0xb5, index);
            self.pop_stack();
            self.pop_stack();
        }
        semantic_ty
    }
}
