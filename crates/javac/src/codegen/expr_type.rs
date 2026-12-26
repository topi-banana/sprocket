use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn expr_type(&self, expr: &Expr) -> JType {
        match expr {
            Expr::IntLit(..) => JType::Int,
            Expr::LongLit(..) => JType::Long,
            Expr::FloatLit(..) => JType::Float,
            Expr::DoubleLit(..) => JType::Double,
            Expr::CharLit(..) => JType::Char,
            Expr::BoolLit(..) => JType::Boolean,
            Expr::StringLit(..) => JType::Object("java/lang/String".into()),
            Expr::NullLit(_) => JType::Null,
            Expr::This(_) => JType::Object(self.class.internal_name.clone()),
            Expr::Super(_) => JType::Object(self.class.super_name.clone()),
            Expr::QualifiedThis(name, _) => JType::Object(
                self.class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone()),
            ),
            Expr::QualifiedSuper(name, _) => JType::Object(
                self.class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.super_name.clone()),
            ),
            Expr::SuperQualifier(..) => JType::Object(self.class.super_name.clone()),
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some((ty, _)) = self.class.local_constants.get(name) {
                    return ty.clone();
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return self.semantic_field_type(None, &field);
                }
                if let Some(class) = self.class_internal_for_name(name) {
                    return JType::Object(class);
                }
                JType::Object("java/lang/Object".into())
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    return JType::Int;
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return self.semantic_field_type(Some(receiver), &field);
                }
                JType::Object("java/lang/Object".into())
            }
            Expr::New { type_name, .. } => JType::Object(type_name.clone()),
            Expr::ClassLit { .. } => JType::Object("java/lang/Class".into()),
            Expr::NewArray {
                element,
                dims,
                init,
                ..
            } => {
                let count = if dims.is_empty() {
                    usize::from(init.is_some())
                } else {
                    dims.len()
                };
                let mut ty = element.clone();
                for _ in 0..count {
                    ty = JType::Array(Box::new(ty));
                }
                ty
            }
            Expr::ArrayAccess { array, .. } => match self.expr_type(array) {
                JType::Array(element) => *element,
                _ => JType::Object("java/lang/Object".into()),
            },
            Expr::ArrayInit { .. } => {
                JType::Array(Box::new(JType::Object("java/lang/Object".into())))
            }
            Expr::Instanceof { .. } => JType::Boolean,
            Expr::Unary { op, expr, .. } => {
                let inner = self.expr_type(expr);
                match op {
                    UnaryOp::Not => JType::Boolean,
                    UnaryOp::Plus | UnaryOp::Minus | UnaryOp::BitNot => {
                        if inner.is_int_like() {
                            JType::Int
                        } else {
                            inner
                        }
                    }
                    UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                        inner
                    }
                }
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.expr_type(lhs);
                let right = self.expr_type(rhs);
                let left_num = if left.is_reference() {
                    unboxed_type(&left).unwrap_or_else(|| left.clone())
                } else {
                    left.clone()
                };
                let right_num = if right.is_reference() {
                    unboxed_type(&right).unwrap_or_else(|| right.clone())
                } else {
                    right.clone()
                };
                match op {
                    BinOp::Eq
                    | BinOp::Ne
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
                    | BinOp::AndAnd
                    | BinOp::OrOr => JType::Boolean,
                    BinOp::Add => {
                        if is_string(&left) || is_string(&right) {
                            JType::Object("java/lang/String".into())
                        } else {
                            numeric_promote(&left_num, &right_num)
                        }
                    }
                    BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        numeric_promote(&left_num, &right_num)
                    }
                    BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
                        if left_num == JType::Long {
                            JType::Long
                        } else {
                            JType::Int
                        }
                    }
                    BinOp::And | BinOp::Or | BinOp::Xor => {
                        if left == JType::Boolean && right == JType::Boolean {
                            JType::Boolean
                        } else {
                            numeric_promote(&left_num, &right_num)
                        }
                    }
                }
            }
            Expr::Assign { lhs, .. } => self.lvalue_type(lhs),
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => self.ternary_type(then_expr, else_expr),
            Expr::Cast { ty, .. } => ty.clone(),
            Expr::Call { callee, args, .. } => {
                if let Expr::Super(_) | Expr::This(_) = callee.as_ref() {
                    return JType::Void;
                }
                if let Some((info, _)) = self.resolve_call(callee, args) {
                    self.compute_call_generic_cached(callee, args, &info, None)
                        .return_erased
                } else {
                    JType::Object("java/lang/Object".into())
                }
            }
        }
    }
}
