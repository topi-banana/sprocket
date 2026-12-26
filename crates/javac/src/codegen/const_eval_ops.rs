use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn eval_unary_const(
        &self,
        op: &UnaryOp,
        inner: &Expr,
        ty: JType,
    ) -> Option<ConstValue> {
        let inner_ty = self.expr_type(inner);
        let value = self.eval_const(inner)?;
        match op {
            UnaryOp::Plus => {
                if matches!(ty, JType::Boolean | JType::Object(_) | JType::Array(_)) {
                    None
                } else if ty.is_int_like() {
                    coerce_const(value, &inner_ty, &JType::Int)
                } else {
                    coerce_const(value, &inner_ty, &ty)
                }
            }
            UnaryOp::Minus => match ty {
                JType::Long => Some(ConstValue::Long(-const_to_i64(&value)?)),
                JType::Float => Some(ConstValue::Float((-const_to_f32(&value)?).to_bits())),
                JType::Double => Some(ConstValue::Double((-const_to_f64(&value)?).to_bits())),
                JType::Byte | JType::Short | JType::Char | JType::Int => {
                    let value = const_to_i32_inner(&value)?;
                    Some(ConstValue::Integer(coerce_integral_i32(
                        value.wrapping_neg(),
                        &ty,
                    )))
                }
                _ => None,
            },
            UnaryOp::BitNot => match ty {
                JType::Long => Some(ConstValue::Long(!const_to_i64(&value)?)),
                JType::Byte | JType::Short | JType::Char | JType::Int => {
                    let value = const_to_i32_inner(&value)?;
                    Some(ConstValue::Integer(coerce_integral_i32(!value, &ty)))
                }
                _ => None,
            },
            UnaryOp::Not => {
                if matches!(inner_ty, JType::Boolean) {
                    let value = const_to_i32_inner(&value)?;
                    if value == 0 {
                        Some(ConstValue::Integer(1))
                    } else {
                        Some(ConstValue::Integer(0))
                    }
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub(crate) fn eval_cast_const(&self, target: &JType, inner: &Expr) -> Option<ConstValue> {
        let value = self.eval_const(inner)?;
        let source = self.expr_type(inner);
        if source == *target {
            return Some(value);
        }
        if matches!(target, JType::Boolean) {
            if source == JType::Boolean {
                let normalized = i32::from(const_to_i32_inner(&value)? != 0);
                return Some(ConstValue::Integer(normalized));
            }
            return None;
        }
        if matches!(
            target,
            JType::Byte
                | JType::Short
                | JType::Char
                | JType::Int
                | JType::Long
                | JType::Float
                | JType::Double
        ) {
            if !is_numeric_type(&source) && source != JType::Boolean {
                return None;
            }
            if source == JType::Boolean {
                return None;
            }
            return coerce_const(value, &source, target);
        }
        if matches!(target, JType::Object(name) if name == "java/lang/String") {
            if let ConstValue::String(value) = value {
                return Some(ConstValue::String(value));
            }
        }
        None
    }

    pub(crate) fn eval_ternary_const(
        &self,
        cond: &Expr,
        then_expr: &Expr,
        else_expr: &Expr,
        ty: JType,
    ) -> Option<ConstValue> {
        let condition = self.eval_const(cond)?;
        let truthy = const_to_i32_inner(&condition)? != 0;
        let then_ty = self.expr_type(then_expr);
        let else_ty = self.expr_type(else_expr);
        let then_value = self.eval_const(then_expr)?;
        let else_value = self.eval_const(else_expr)?;
        let (value, branch_ty) = if truthy {
            (then_value, then_ty)
        } else {
            (else_value, else_ty)
        };
        if is_string(&ty) {
            if let ConstValue::String(text) = value {
                return Some(ConstValue::String(text));
            }
            if let Some(text) = const_display(&value, &branch_ty) {
                return Some(ConstValue::String(text));
            }
            return None;
        }
        coerce_const(value, &branch_ty, &ty)
    }
}
