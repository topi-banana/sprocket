use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_name_expr(&mut self, expr: &Expr, name: &str) -> JType {
        if let Some((slot, ty)) = self.active_local(name) {
            self.emit_load(&ty, slot);
            ty
        } else if let Some((field, chain)) = self.lookup_field_chain(name) {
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
            if field.flags & ACC_STATIC != 0 {
                let index = self
                    .pool
                    .fieldref(&owner, &field.name, &field.ty.descriptor());
                self.emit_u2(0xb2, index);
                self.push_stack(VType::from_jtype(&field.ty));
            } else {
                if chain.is_empty() {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                } else {
                    let _ = self.emit_load_this_at_chain(&chain);
                }
                let index = self
                    .pool
                    .fieldref(&owner, &field.name, &field.ty.descriptor());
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
        } else if let Some((field, owner)) = self.lookup_static_import_field(name) {
            let index = self
                .pool
                .fieldref(&owner, &field.name, &field.ty.descriptor());
            self.emit_u2(0xb2, index);
            self.push_stack(VType::from_jtype(&field.ty));
            field.ty
        } else {
            // Class reference expression; not a value.
            JType::Object(
                self.class_internal_for_name(name)
                    .unwrap_or_else(|| "java/lang/Object".into()),
            )
        }
    }
}
