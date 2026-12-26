use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn current_this_vtype(&self) -> VType {
        if self.method.is_constructor
            && self.method.flags & ACC_STATIC == 0
            && !self.this_initialized
        {
            VType::UninitializedThis
        } else {
            VType::Object(self.class.internal_name.clone())
        }
    }
    pub(crate) fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
        let value = self.eval_const(expr)?;
        const_to_i64(&value)
    }
    pub(crate) fn active_local_const(&self, name: &str) -> Option<ConstValue> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .and_then(|(_, local)| local.const_value.clone())
    }
    pub(crate) fn eval_const_string(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::StringLit(value, _) => Some(value.clone()),
            Expr::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
                ..
            } if is_string(&self.expr_type(expr)) => {
                let mut left = self.const_to_concat_string(lhs)?;
                let right = self.const_to_concat_string(rhs)?;
                left.push_str(&right);
                Some(left)
            }
            _ => match self.eval_const(expr) {
                Some(ConstValue::String(value)) => Some(value),
                _ => None,
            },
        }
    }
    pub(crate) fn const_to_concat_string(&self, expr: &Expr) -> Option<String> {
        let ty = self.expr_type(expr);
        if is_string(&ty) {
            return self.eval_const_string(expr);
        }
        let value = self.eval_const(expr)?;
        const_display(&value, &ty)
    }
    pub(crate) fn lowered_const_value(&self, expr: &Expr) -> Option<ConstValue> {
        match expr {
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let condition = self.eval_const(cond)?;
                let truthy = const_to_i32_inner(&condition)? != 0;
                let (branch, branch_ty) = if truthy {
                    (then_expr.as_ref(), self.expr_type(then_expr))
                } else {
                    (else_expr.as_ref(), self.expr_type(else_expr))
                };
                if matches!(branch, Expr::NullLit(_)) {
                    return None;
                }
                let value = self.lowered_const_value(branch)?;
                let target = self.expr_type(expr);
                if is_string(&target) {
                    if let ConstValue::String(text) = value {
                        return Some(ConstValue::String(text));
                    }
                    return const_display(&value, &branch_ty).map(ConstValue::String);
                }
                coerce_const(value, &branch_ty, &target)
            }
            _ => self.eval_const(expr),
        }
    }
    pub(crate) fn const_eval(&self, expr: &Expr) -> Option<ConstValue> {
        self.eval_const(expr)
    }
}
