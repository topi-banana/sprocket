use super::*;

pub(crate) fn expr_has_assert(_expr: &Expr) -> bool {
    false
}
pub(crate) fn stmt_has_assert(statement: &Stmt) -> bool {
    match statement {
        Stmt::Block(block) => block.statements.iter().any(stmt_has_assert),
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            stmt_has_assert(then_branch)
                || else_branch
                    .as_ref()
                    .is_some_and(|branch| stmt_has_assert(branch))
        }
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::For { body, .. }
        | Stmt::EnhancedFor { body, .. } => stmt_has_assert(body),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            body.statements.iter().any(stmt_has_assert)
                || catches
                    .iter()
                    .any(|clause| clause.body.statements.iter().any(stmt_has_assert))
                || finally
                    .as_ref()
                    .is_some_and(|block| block.statements.iter().any(stmt_has_assert))
        }
        Stmt::Switch { cases, .. } => cases
            .iter()
            .any(|case| case.statements.iter().any(stmt_has_assert)),
        Stmt::Assert { cond, .. } => eval_int(cond) != Some(1),
        _ => false,
    }
}
pub(crate) fn block_has_assert(block: &Block) -> bool {
    block.statements.iter().any(stmt_has_assert)
}
pub(crate) fn const_literal_expr(value: &ConstValue, ty: &JType) -> Expr {
    match value {
        ConstValue::Integer(value) => match ty {
            JType::Boolean => Expr::BoolLit(*value != 0, 0),
            JType::Char => Expr::CharLit(*value as u16, 0),
            _ => Expr::IntLit(*value, 0),
        },
        ConstValue::Long(value) => Expr::LongLit(*value, 0),
        ConstValue::Float(bits) => Expr::FloatLit(*bits, 0),
        ConstValue::Double(bits) => Expr::DoubleLit(*bits, 0),
        ConstValue::String(value) => Expr::StringLit(value.clone(), 0),
    }
}
pub(crate) fn replace_field_constants(expr: &Expr, fields: &[FieldDecl]) -> Expr {
    match expr {
        Expr::Name(name, line) => {
            if let Some(field) = fields.iter().rev().find(|field| &field.name == name) {
                if let Some(constant) = &field.constant {
                    let mut literal = const_literal_expr(constant, &field.ty);
                    *literal.line_mut() = *line;
                    return literal;
                }
            }
            expr.clone()
        }
        Expr::Unary { op, expr, line } => Expr::Unary {
            op: *op,
            expr: Box::new(replace_field_constants(expr, fields)),
            line: *line,
        },
        Expr::Binary { op, lhs, rhs, line } => Expr::Binary {
            op: *op,
            lhs: Box::new(replace_field_constants(lhs, fields)),
            rhs: Box::new(replace_field_constants(rhs, fields)),
            line: *line,
        },
        Expr::Cast {
            ty,
            extra_bounds,
            expr,
            line,
        } => Expr::Cast {
            ty: ty.clone(),
            extra_bounds: extra_bounds.clone(),
            expr: Box::new(replace_field_constants(expr, fields)),
            line: *line,
        },
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            line,
        } => Expr::Ternary {
            cond: Box::new(replace_field_constants(cond, fields)),
            then_expr: Box::new(replace_field_constants(then_expr, fields)),
            else_expr: Box::new(replace_field_constants(else_expr, fields)),
            line: *line,
        },
        _ => expr.clone(),
    }
}
pub(crate) fn constant_value(expr: &Expr, ty: &JType) -> Option<ConstValue> {
    match ty {
        JType::Boolean => eval_int(expr).map(|value| ConstValue::Integer(i32::from(value != 0))),
        JType::Byte | JType::Short | JType::Char | JType::Int => {
            eval_int(expr).map(|value| ConstValue::Integer(value as i32))
        }
        JType::Long => eval_int(expr).map(ConstValue::Long),
        JType::Float => eval_float(expr).map(|value| ConstValue::Float(value.to_bits())),
        JType::Double => eval_double(expr).map(|value| ConstValue::Double(value.to_bits())),
        JType::Object(name) if name == "java/lang/String" => {
            eval_string(expr).map(ConstValue::String)
        }
        _ => None,
    }
}
pub(crate) fn eval_int(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::IntLit(value, _) => Some(i64::from(*value)),
        Expr::LongLit(value, _) => Some(*value),
        Expr::CharLit(value, _) => Some(i64::from(*value)),
        Expr::BoolLit(value, _) => Some(i64::from(*value)),
        Expr::Unary { op, expr, .. } => {
            let value = eval_int(expr)?;
            Some(match op {
                UnaryOp::Plus => value,
                UnaryOp::Minus => value.wrapping_neg(),
                UnaryOp::BitNot => !value,
                UnaryOp::Not => i64::from(value == 0),
                _ => return None,
            })
        }
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_int(lhs)?;
            let right = eval_int(rhs)?;
            Some(match op {
                BinOp::Add => left.wrapping_add(right),
                BinOp::Sub => left.wrapping_sub(right),
                BinOp::Mul => left.wrapping_mul(right),
                BinOp::Div => left.checked_div(right)?,
                BinOp::Rem => left.checked_rem(right)?,
                BinOp::Shl => left.wrapping_shl(right as u32),
                BinOp::Shr => left.wrapping_shr(right as u32),
                BinOp::Ushr => ((left as u64).wrapping_shr(right as u32)) as i64,
                BinOp::And => left & right,
                BinOp::Or => left | right,
                BinOp::Xor => left ^ right,
                BinOp::Eq => i64::from(left == right),
                BinOp::Ne => i64::from(left != right),
                BinOp::Lt => i64::from(left < right),
                BinOp::Le => i64::from(left <= right),
                BinOp::Gt => i64::from(left > right),
                BinOp::Ge => i64::from(left >= right),
                BinOp::AndAnd => i64::from(left != 0 && right != 0),
                BinOp::OrOr => i64::from(left != 0 || right != 0),
            })
        }
        Expr::Cast { ty, expr, .. } => {
            let value = eval_int(expr)?;
            Some(match ty {
                JType::Byte => i64::from(value as i8),
                JType::Short => i64::from(value as i16),
                JType::Char => i64::from(value as u16),
                JType::Int => i64::from(value as i32),
                JType::Long => value,
                _ => return None,
            })
        }
        _ => None,
    }
}
pub(crate) fn eval_float(expr: &Expr) -> Option<f32> {
    match expr {
        Expr::FloatLit(bits, _) => Some(f32::from_bits(*bits)),
        Expr::IntLit(value, _) => Some(*value as f32),
        Expr::CharLit(value, _) => Some(f32::from(*value)),
        Expr::Unary {
            op: UnaryOp::Minus,
            expr,
            ..
        } => Some(-eval_float(expr)?),
        Expr::Unary {
            op: UnaryOp::Plus,
            expr,
            ..
        } => eval_float(expr),
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_float(lhs)?;
            let right = eval_float(rhs)?;
            Some(match op {
                BinOp::Add => left + right,
                BinOp::Sub => left - right,
                BinOp::Mul => left * right,
                BinOp::Div => left / right,
                BinOp::Rem => left % right,
                _ => return None,
            })
        }
        _ => None,
    }
}
pub(crate) fn eval_double(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::DoubleLit(bits, _) => Some(f64::from_bits(*bits)),
        Expr::FloatLit(bits, _) => Some(f64::from(f32::from_bits(*bits))),
        Expr::IntLit(value, _) => Some(f64::from(*value)),
        Expr::LongLit(value, _) => Some(*value as f64),
        Expr::CharLit(value, _) => Some(f64::from(*value)),
        Expr::Unary {
            op: UnaryOp::Minus,
            expr,
            ..
        } => Some(-eval_double(expr)?),
        Expr::Unary {
            op: UnaryOp::Plus,
            expr,
            ..
        } => eval_double(expr),
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_double(lhs)?;
            let right = eval_double(rhs)?;
            Some(match op {
                BinOp::Add => left + right,
                BinOp::Sub => left - right,
                BinOp::Mul => left * right,
                BinOp::Div => left / right,
                BinOp::Rem => left % right,
                _ => return None,
            })
        }
        _ => None,
    }
}
pub(crate) fn eval_string(expr: &Expr) -> Option<String> {
    match expr {
        Expr::StringLit(value, _) => Some(value.clone()),
        Expr::Cast { expr, .. } => eval_string(expr),
        Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        } => {
            let mut left = eval_string(lhs)?;
            let right = eval_string(rhs)?;
            left.push_str(&right);
            Some(left)
        }
        _ => None,
    }
}
