use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn eval_binary_const(
        &self,
        expr: &Expr,
        op: &BinOp,
        lhs: &Expr,
        rhs: &Expr,
        ty: JType,
    ) -> Option<ConstValue> {
        let lhs_ty = self.expr_type(lhs);
        let rhs_ty = self.expr_type(rhs);
        if *op == BinOp::Add && is_string(&ty) {
            return self.eval_const_string(expr).map(ConstValue::String);
        }
        match op {
            BinOp::AndAnd | BinOp::OrOr => {
                if lhs_ty != JType::Boolean || rhs_ty != JType::Boolean {
                    return None;
                }
                let left = const_to_i32_inner(&self.eval_const(lhs)?)? != 0;
                let right = const_to_i32_inner(&self.eval_const(rhs)?)? != 0;
                let result = if *op == BinOp::AndAnd {
                    left && right
                } else {
                    left || right
                };
                Some(ConstValue::Integer(i32::from(result)))
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let left_value = self.eval_const(lhs)?;
                let right_value = self.eval_const(rhs)?;
                if lhs_ty == JType::Boolean && rhs_ty == JType::Boolean {
                    if !matches!(op, BinOp::Eq | BinOp::Ne) {
                        return None;
                    }
                    let left = const_to_i32_inner(&left_value)? != 0;
                    let right = const_to_i32_inner(&right_value)? != 0;
                    return Some(ConstValue::Integer(i32::from(if *op == BinOp::Eq {
                        left == right
                    } else {
                        left != right
                    })));
                }
                if !is_numeric_type(&lhs_ty) || !is_numeric_type(&rhs_ty) {
                    return None;
                }
                let promoted = numeric_promote(&lhs_ty, &rhs_ty);
                let left = coerce_const(left_value, &lhs_ty, &promoted)?;
                let right = coerce_const(right_value, &rhs_ty, &promoted)?;
                let result = compare_numeric(&left, &right, *op, &promoted)?;
                Some(ConstValue::Integer(i32::from(result)))
            }
            BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
                let shift_ty = if ty == JType::Long {
                    JType::Long
                } else {
                    JType::Int
                };
                let left_value = self.eval_const(lhs)?;
                let right_value = self.eval_const(rhs)?;
                let left = coerce_const(left_value, &lhs_ty, &shift_ty)?;
                let shifted_by = const_to_i64(&right_value)? as u32;
                if shift_ty == JType::Long {
                    let left = const_to_i64(&left)?;
                    let amount = shifted_by & 0x3f;
                    Some(ConstValue::Long(match op {
                        BinOp::Shl => left.wrapping_shl(amount),
                        BinOp::Shr => left.wrapping_shr(amount),
                        BinOp::Ushr => ((left as u64).wrapping_shr(amount)) as i64,
                        _ => return None,
                    }))
                } else {
                    let left = const_to_i32_inner(&left)?;
                    let amount = shifted_by & 0x1f;
                    Some(ConstValue::Integer(match op {
                        BinOp::Shl => left.wrapping_shl(amount),
                        BinOp::Shr => left.wrapping_shr(amount),
                        BinOp::Ushr => ((left as u32).wrapping_shr(amount)) as i32,
                        _ => return None,
                    }))
                }
            }
            BinOp::And | BinOp::Or | BinOp::Xor
                if lhs_ty == JType::Boolean && rhs_ty == JType::Boolean =>
            {
                let left = const_to_i32_inner(&self.eval_const(lhs)?)? != 0;
                let right = const_to_i32_inner(&self.eval_const(rhs)?)? != 0;
                let result = match op {
                    BinOp::And => left & right,
                    BinOp::Or => left | right,
                    BinOp::Xor => left ^ right,
                    _ => false,
                };
                Some(ConstValue::Integer(i32::from(result)))
            }
            BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Rem
            | BinOp::And
            | BinOp::Or
            | BinOp::Xor => {
                if !is_numeric_type(&lhs_ty) || !is_numeric_type(&rhs_ty) {
                    return None;
                }
                let left_value = self.eval_const(lhs)?;
                let right_value = self.eval_const(rhs)?;
                let promoted = numeric_promote(&lhs_ty, &rhs_ty);
                let left = coerce_const(left_value, &lhs_ty, &promoted)?;
                let right = coerce_const(right_value, &rhs_ty, &promoted)?;
                let result = match promoted {
                    JType::Long => {
                        let left = const_to_i64(&left)?;
                        let right = const_to_i64(&right)?;
                        ConstValue::Long(match op {
                            BinOp::Add => left.wrapping_add(right),
                            BinOp::Sub => left.wrapping_sub(right),
                            BinOp::Mul => left.wrapping_mul(right),
                            BinOp::Div => {
                                if right == 0 {
                                    return None;
                                }
                                if left == i64::MIN && right == -1 {
                                    i64::MIN
                                } else {
                                    left / right
                                }
                            }
                            BinOp::Rem => {
                                if right == 0 {
                                    return None;
                                }
                                if left == i64::MIN && right == -1 {
                                    0
                                } else {
                                    left % right
                                }
                            }
                            BinOp::And => left & right,
                            BinOp::Or => left | right,
                            BinOp::Xor => left ^ right,
                            _ => return None,
                        })
                    }
                    JType::Float => {
                        let left = const_to_f32(&left)?;
                        let right = const_to_f32(&right)?;
                        let result = match op {
                            BinOp::Add => left + right,
                            BinOp::Sub => left - right,
                            BinOp::Mul => left * right,
                            BinOp::Div => left / right,
                            BinOp::Rem => left % right,
                            _ => return None,
                        };
                        ConstValue::Float(result.to_bits())
                    }
                    JType::Double => {
                        let left = const_to_f64(&left)?;
                        let right = const_to_f64(&right)?;
                        let result = match op {
                            BinOp::Add => left + right,
                            BinOp::Sub => left - right,
                            BinOp::Mul => left * right,
                            BinOp::Div => left / right,
                            BinOp::Rem => left % right,
                            _ => return None,
                        };
                        ConstValue::Double(result.to_bits())
                    }
                    _ => {
                        let left = const_to_i32_inner(&left)?;
                        let right = const_to_i32_inner(&right)?;
                        ConstValue::Integer(match op {
                            BinOp::Add => left.wrapping_add(right),
                            BinOp::Sub => left.wrapping_sub(right),
                            BinOp::Mul => left.wrapping_mul(right),
                            BinOp::Div => {
                                if right == 0 {
                                    return None;
                                }
                                if left == i32::MIN && right == -1 {
                                    i32::MIN
                                } else {
                                    left / right
                                }
                            }
                            BinOp::Rem => {
                                if right == 0 {
                                    return None;
                                }
                                if left == i32::MIN && right == -1 {
                                    0
                                } else {
                                    left % right
                                }
                            }
                            BinOp::And => left & right,
                            BinOp::Or => left | right,
                            BinOp::Xor => left ^ right,
                            _ => return None,
                        })
                    }
                };
                Some(result)
            }
        }
    }
}
