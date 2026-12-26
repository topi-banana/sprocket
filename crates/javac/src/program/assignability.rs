use super::*;

#[allow(dead_code)]
pub(crate) fn simple_assignable(from: &JType, to: &JType) -> bool {
    if from == to {
        return true;
    }
    if matches!(from, JType::Null) && to.is_reference() {
        return true;
    }
    match (from, to) {
        (JType::Byte, JType::Short | JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Int, JType::Long | JType::Float | JType::Double)
        | (JType::Long, JType::Float | JType::Double)
        | (JType::Float, JType::Double) => true,
        (JType::Object(from), JType::Object(to)) => {
            to == "java/lang/Object" || from == to || crate::jdk_lookup::is_subtype_name(from, to)
        }
        (JType::Array(_), JType::Object(name)) => {
            name == "java/lang/Object"
                || name == "java/lang/Cloneable"
                || name == "java/io/Serializable"
        }
        (JType::Array(a), JType::Array(b)) => simple_assignable(a, b),
        _ => false,
    }
}

pub(crate) fn coerce_field_const(value: ConstValue, ty: &JType) -> Option<ConstValue> {
    match (value, ty) {
        (ConstValue::Integer(value), JType::Boolean) => {
            Some(ConstValue::Integer(i32::from(value != 0)))
        }
        (ConstValue::Integer(value), JType::Byte) => {
            Some(ConstValue::Integer(i32::from(value as i8)))
        }
        (ConstValue::Integer(value), JType::Short) => {
            Some(ConstValue::Integer(i32::from(value as i16)))
        }
        (ConstValue::Integer(value), JType::Char) => {
            Some(ConstValue::Integer(i32::from(value as u16)))
        }
        (ConstValue::Integer(value), JType::Int) => Some(ConstValue::Integer(value)),
        (ConstValue::Integer(value), JType::Long) => Some(ConstValue::Long(i64::from(value))),
        (ConstValue::Integer(value), JType::Float) => {
            Some(ConstValue::Float((value as f32).to_bits()))
        }
        (ConstValue::Integer(value), JType::Double) => {
            Some(ConstValue::Double((value as f64).to_bits()))
        }
        (ConstValue::Long(value), JType::Long) => Some(ConstValue::Long(value)),
        (ConstValue::Long(value), JType::Int) => Some(ConstValue::Integer(value as i32)),
        (ConstValue::Float(bits), JType::Float) => Some(ConstValue::Float(bits)),
        (ConstValue::Double(bits), JType::Double) => Some(ConstValue::Double(bits)),
        (ConstValue::String(value), JType::Object(name)) if name == "java/lang/String" => {
            Some(ConstValue::String(value))
        }
        (other, _) => Some(other),
    }
}

pub(crate) fn expr_dotted_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(name, _) => Some(name.clone()),
        Expr::Field { receiver, name, .. } => {
            let mut base = expr_dotted_name(receiver)?;
            base.push('.');
            base.push_str(name);
            Some(base)
        }
        _ => None,
    }
}

pub(crate) fn resolve_class_in_source(
    name: &str,
    class: &ClassDecl,
    classes: &[ClassDecl],
) -> Option<String> {
    if let Some(internal) = class.declared.get(name) {
        return Some(internal.clone());
    }
    if let Some(imported) = class.imports.get(name) {
        let internal = imported.replace('.', "/");
        if classes.iter().any(|item| item.internal_name == internal)
            || crate::jdk_lookup::class_info(&internal).is_some()
        {
            return Some(internal);
        }
    }
    if let Some(found) = classes.iter().find(|item| item.name == name) {
        return Some(found.internal_name.clone());
    }
    let slash = name.replace('.', "/");
    if classes.iter().any(|item| item.internal_name == slash) {
        return Some(slash);
    }
    None
}

pub(crate) fn eval_class_const_local(
    expr: &Expr,
    class: &ClassDecl,
    classes: &[ClassDecl],
) -> Option<ConstValue> {
    match expr {
        Expr::Name(name, _) => {
            if let Some(field) = class.fields.iter().rev().find(|field| &field.name == name) {
                if let Some(constant) = &field.constant {
                    return Some(constant.clone());
                }
            }
            if let Some(owner) = class.static_imports.get(name) {
                let owner_internal = owner.replace('.', "/");
                if let Some(target) = classes
                    .iter()
                    .find(|item| item.internal_name == owner_internal)
                {
                    if let Some(field) = target.fields.iter().find(|field| &field.name == name) {
                        if let Some(constant) = &field.constant {
                            return Some(constant.clone());
                        }
                    }
                }
            }
            None
        }
        Expr::Field { receiver, name, .. } => {
            let dotted = expr_dotted_name(receiver)?;
            let internal = resolve_class_in_source(&dotted, class, classes)?;
            let target = classes.iter().find(|item| item.internal_name == internal)?;
            let field = target.fields.iter().find(|field| &field.name == name)?;
            field.constant.clone()
        }
        Expr::IntLit(value, _) => Some(ConstValue::Integer(*value)),
        Expr::LongLit(value, _) => Some(ConstValue::Long(*value)),
        Expr::FloatLit(bits, _) => Some(ConstValue::Float(*bits)),
        Expr::DoubleLit(bits, _) => Some(ConstValue::Double(*bits)),
        Expr::CharLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::BoolLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::StringLit(value, _) => Some(ConstValue::String(value.clone())),
        Expr::Cast { expr, .. } => eval_class_const_local(expr, class, classes),
        Expr::Unary { op, expr, .. } => match op {
            crate::model::UnaryOp::Plus => eval_class_const_local(expr, class, classes),
            crate::model::UnaryOp::Minus => match eval_class_const_local(expr, class, classes)? {
                ConstValue::Integer(value) => Some(ConstValue::Integer(value.wrapping_neg())),
                ConstValue::Long(value) => Some(ConstValue::Long(value.wrapping_neg())),
                ConstValue::Float(bits) => {
                    Some(ConstValue::Float((-f32::from_bits(bits)).to_bits()))
                }
                ConstValue::Double(bits) => {
                    Some(ConstValue::Double((-f64::from_bits(bits)).to_bits()))
                }
                other => Some(other),
            },
            crate::model::UnaryOp::BitNot => match eval_class_const_local(expr, class, classes)? {
                ConstValue::Integer(value) => Some(ConstValue::Integer(!value)),
                ConstValue::Long(value) => Some(ConstValue::Long(!value)),
                _ => None,
            },
            crate::model::UnaryOp::Not => match eval_class_const_local(expr, class, classes)? {
                ConstValue::Integer(value) => Some(ConstValue::Integer(i32::from(value == 0))),
                ConstValue::Long(value) => Some(ConstValue::Integer(i32::from(value == 0))),
                _ => None,
            },
            _ => None,
        },
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_class_const_local(lhs, class, classes)?;
            let right = eval_class_const_local(rhs, class, classes)?;
            if matches!(op, crate::model::BinOp::Add)
                && (matches!(left, ConstValue::String(_)) || matches!(right, ConstValue::String(_)))
            {
                let ls = match left {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(lhs))?,
                };
                let rs = match right {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(rhs))?,
                };
                return Some(ConstValue::String(format!("{ls}{rs}")));
            }
            if let (Some(l), Some(r)) = (const_to_i64_local(&left), const_to_i64_local(&right)) {
                let l = l as i32;
                let r = r as i32;
                let is_long =
                    matches!(left, ConstValue::Long(_)) || matches!(right, ConstValue::Long(_));
                let value = match op {
                    crate::model::BinOp::Add => l.wrapping_add(r),
                    crate::model::BinOp::Sub => l.wrapping_sub(r),
                    crate::model::BinOp::Mul => l.wrapping_mul(r),
                    crate::model::BinOp::Div if r != 0 => l.wrapping_div(r),
                    crate::model::BinOp::Rem if r != 0 => l.wrapping_rem(r),
                    crate::model::BinOp::And => l & r,
                    crate::model::BinOp::Or => l | r,
                    crate::model::BinOp::Xor => l ^ r,
                    crate::model::BinOp::Shl => l.wrapping_shl(r as u32),
                    crate::model::BinOp::Shr => l.wrapping_shr(r as u32),
                    crate::model::BinOp::Ushr => ((l as u32).wrapping_shr(r as u32)) as i32,
                    crate::model::BinOp::Eq => i32::from(l == r),
                    crate::model::BinOp::Ne => i32::from(l != r),
                    crate::model::BinOp::Lt => i32::from(l < r),
                    crate::model::BinOp::Le => i32::from(l <= r),
                    crate::model::BinOp::Gt => i32::from(l > r),
                    crate::model::BinOp::Ge => i32::from(l >= r),
                    _ => return None,
                };
                if is_long
                    && !matches!(
                        op,
                        crate::model::BinOp::Eq
                            | crate::model::BinOp::Ne
                            | crate::model::BinOp::Lt
                            | crate::model::BinOp::Le
                            | crate::model::BinOp::Gt
                            | crate::model::BinOp::Ge
                    )
                {
                    return Some(ConstValue::Long(i64::from(value)));
                }
                return Some(ConstValue::Integer(value));
            }
            let l = const_to_f64_local(&left)?;
            let r = const_to_f64_local(&right)?;
            let value = match op {
                crate::model::BinOp::Add => l + r,
                crate::model::BinOp::Sub => l - r,
                crate::model::BinOp::Mul => l * r,
                crate::model::BinOp::Div => l / r,
                crate::model::BinOp::Rem => l % r,
                _ => return None,
            };
            if matches!(left, ConstValue::Double(_)) || matches!(right, ConstValue::Double(_)) {
                Some(ConstValue::Double(value.to_bits()))
            } else {
                Some(ConstValue::Float((value as f32).to_bits()))
            }
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            let cond = eval_class_const_local(cond, class, classes)?;
            if const_to_i64_local(&cond)? != 0 {
                eval_class_const_local(then_expr, class, classes)
            } else {
                eval_class_const_local(else_expr, class, classes)
            }
        }
        _ => None,
    }
}
