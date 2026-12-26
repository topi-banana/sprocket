use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_const_value(&mut self, value: &ConstValue) {
        match value {
            ConstValue::Integer(value) => self.emit_int(*value),
            ConstValue::Long(value) => self.emit_long(*value),
            ConstValue::Float(bits) => self.emit_float(*bits),
            ConstValue::Double(bits) => self.emit_double(*bits),
            ConstValue::String(value) => {
                let index = self.pool.string(value);
                self.emit_ldc(index);
                self.push_stack(VType::Object("java/lang/String".into()));
            }
        }
    }
    pub(crate) fn emit_constant_class_refs(&mut self, expr: &Expr) {
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                self.emit_constant_class_refs(lhs);
                self.emit_constant_class_refs(rhs);
            }
            Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.emit_constant_class_refs(expr);
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.emit_constant_class_refs(cond);
                self.emit_constant_class_refs(then_expr);
                self.emit_constant_class_refs(else_expr);
            }
            Expr::Name(name, _) => {
                if self.active_local(name).is_some()
                    || self.class.local_constants.contains_key(name)
                {
                    return;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    if !field.owner.is_empty()
                        && (self.program.class_by_internal(&field.owner).is_some()
                            || crate::jdk_lookup::class_info(&field.owner).is_some())
                    {
                        self.pool.class(&field.owner);
                    }
                }
            }
            Expr::Field { receiver, .. } => {
                if let JType::Object(name) = self.expr_type(receiver) {
                    if self.program.class_by_internal(&name).is_some()
                        || crate::jdk_lookup::class_info(&name).is_some()
                    {
                        self.pool.class(&name);
                    }
                }
            }
            _ => {}
        }
    }
}
