use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_field_expr(
        &mut self,
        expr: &Expr,
        receiver: &Expr,
        name: &str,
        site_id: u32,
    ) -> JType {
        if let Expr::QualifiedSuper(target_name, _) = receiver
            && let Some((_, lookup)) = self.qualified_super_parts(target_name)
            && let Some(field) = resolve_field_in_hierarchy(self.program, &lookup, name)
        {
            if let Some(accessor) = self
                .program
                .qualified_super_accessors
                .get(&site_id)
                .and_then(|list| list.first())
                .cloned()
            {
                if accessor.has_receiver {
                    self.emit_expr(receiver);
                    self.pop_stack();
                } else {
                    self.emit_expr(receiver);
                    self.pop_stack();
                    self.emit_op(0x57);
                }
                let methodref =
                    self.pool
                        .methodref(&accessor.acc_owner, &accessor.name, &accessor.descriptor);
                self.emit_u2(0xb8, methodref);
                self.push_stack(VType::from_jtype(&accessor.return_ty));
                return field.ty;
            }
        }
        if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
            self.emit_expr_typed(receiver);
            self.pop_stack();
            self.emit_op(0xbe);
            self.push_stack(VType::Int);
            return JType::Int;
        }
        if let Some(field) = self.resolve_field_expr(receiver, name) {
            if let Some(value) = field.constant.clone() {
                if field.flags & ACC_STATIC != 0 {
                    if self.receiver_class_name(receiver).is_none() {
                        self.emit_expr_void(receiver);
                    }
                } else {
                    self.emit_expr(receiver);
                    let require = self.pool.methodref(
                        "java/util/Objects",
                        "requireNonNull",
                        "(Ljava/lang/Object;)Ljava/lang/Object;",
                    );
                    self.pop_stack();
                    self.emit_u2(0xb8, require);
                    self.push_stack(VType::Object("java/lang/Object".into()));
                    self.pop_stack();
                    self.emit_op(0x57);
                }
                self.emit_const_value(&value);
                return field.ty;
            }
            let descriptor = field.ty.descriptor();
            let owner = self.field_site_owner(receiver, &field);
            let semantic_ty = self.semantic_field_type(Some(receiver), &field);
            if field.flags & ACC_STATIC != 0 {
                if self.receiver_class_name(receiver).is_none() {
                    self.emit_expr_void(receiver);
                }
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.emit_u2(0xb2, index);
                self.push_stack(VType::from_jtype(&field.ty));
            } else {
                self.emit_expr_typed(receiver);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.pop_stack();
                self.emit_u2(0xb4, index);
                self.push_stack(VType::from_jtype(&field.ty));
            }
            if semantic_ty != field.ty && !self.raw_field_access {
                self.convert_stack_line(&field.ty, &semantic_ty, Some(expr.line()));
            }
            if self.raw_field_access {
                field.ty
            } else {
                semantic_ty
            }
        } else {
            // Unsupported/unknown field access.
            self.emit_expr(receiver);
            JType::Object("java/lang/Object".into())
        }
    }
}
