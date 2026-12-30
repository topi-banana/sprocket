use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_cast_expr(
        &mut self,
        ty: &JType,
        extra_bounds: &[JType],
        expr: &Expr,
    ) -> JType {
        if let Expr::Call {
            callee, args, line, ..
        } = expr
            && self.signature_polymorphic_target(callee, args).is_some()
        {
            self.emit_call_ctx(callee, args, *line, Some(ty.clone()));
            return ty.clone();
        }
        let source_ty = self.expr_type(expr);
        let actual_source = self.emit_expr(expr);
        if !extra_bounds.is_empty() {
            for bound in extra_bounds {
                if bound.is_reference()
                    && !self.program.is_assignable(&source_ty, bound)
                    && !self.program.is_assignable(&actual_source, bound)
                {
                    let target_descriptor = bound.descriptor();
                    let target_name = match bound {
                        JType::Object(name) => name.as_str(),
                        _ => target_descriptor.as_str(),
                    };
                    let class_index = self.pool.class(target_name);
                    self.emit_u2(0xc0, class_index);
                }
            }
            if ty.is_reference()
                && (source_ty == JType::Null
                    || actual_source == JType::Null
                    || (!self.program.is_assignable(&source_ty, ty)
                        && !self.program.is_assignable(&actual_source, ty)))
            {
                let target_descriptor = ty.descriptor();
                let target_name = match ty {
                    JType::Object(name) => name.as_str(),
                    _ => target_descriptor.as_str(),
                };
                let class_index = self.pool.class(target_name);
                self.emit_u2(0xc0, class_index);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(ty);
            }
        } else if (source_ty == JType::Null || actual_source == JType::Null)
            && ty.is_reference()
            && !matches!(ty, JType::Object(name) if name == "java/lang/Object")
        {
            let target_descriptor = ty.descriptor();
            let target_name = match ty {
                JType::Object(name) => name.as_str(),
                _ => target_descriptor.as_str(),
            };
            let class_index = self.pool.class(target_name);
            self.emit_u2(0xc0, class_index);
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(ty);
            }
        } else {
            self.emit_cast_conversion(&actual_source, ty);
        }
        ty.clone()
    }
}
