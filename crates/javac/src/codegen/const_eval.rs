use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn eval_const(&self, expr: &Expr) -> Option<ConstValue> {
        let ty = self.expr_type(expr);
        match expr {
            Expr::IntLit(value, _) => Some(ConstValue::Integer(*value)),
            Expr::LongLit(value, _) => Some(ConstValue::Long(*value)),
            Expr::FloatLit(bits, _) => Some(ConstValue::Float(*bits)),
            Expr::DoubleLit(bits, _) => Some(ConstValue::Double(*bits)),
            Expr::CharLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
            Expr::BoolLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
            Expr::StringLit(value, _) => Some(ConstValue::String(value.clone())),
            Expr::Name(name, _) => {
                if self.active_local(name).is_some() {
                    return self.active_local_const(name);
                }
                if let Some((_, value)) = self.class.local_constants.get(name) {
                    return Some(value.clone());
                }
                if let Some(field) = self.lookup_field_in_current(name)
                    && field.flags & 0x0010 != 0
                {
                    return field.constant;
                }
                None
            }
            Expr::Field { receiver, name, .. } => {
                self.receiver_class_name(receiver)?;
                let field = self.resolve_field_expr(receiver, name)?;
                if field.flags & 0x0010 == 0 {
                    return None;
                }
                field.constant
            }
            Expr::Unary { op, expr, .. } => self.eval_unary_const(op, expr, ty),
            Expr::Binary { op, lhs, rhs, .. } => self.eval_binary_const(expr, op, lhs, rhs, ty),
            Expr::Cast {
                ty: target, expr, ..
            } => self.eval_cast_const(target, expr),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => self.eval_ternary_const(cond, then_expr, else_expr, ty),
            _ => None,
        }
    }
}
