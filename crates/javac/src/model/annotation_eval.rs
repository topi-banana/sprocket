use super::*;

pub(crate) fn coerce_annotation_value(
    value: AnnotationValue,
    ty: &JType,
) -> Option<AnnotationValue> {
    match ty {
        JType::Boolean => match value {
            AnnotationValue::Bool(v) => Some(AnnotationValue::Bool(v)),
            AnnotationValue::Int(v) => Some(AnnotationValue::Bool(v != 0)),
            _ => None,
        },
        JType::Byte | JType::Short | JType::Int => match value {
            AnnotationValue::Int(v) => Some(AnnotationValue::Int(v)),
            AnnotationValue::Char(v) => Some(AnnotationValue::Int(i32::from(v))),
            AnnotationValue::Long(v) => Some(AnnotationValue::Int(v as i32)),
            _ => None,
        },
        JType::Char => match value {
            AnnotationValue::Char(v) => Some(AnnotationValue::Char(v)),
            AnnotationValue::Int(v) => Some(AnnotationValue::Char(v as u16)),
            _ => None,
        },
        JType::Long => match value {
            AnnotationValue::Long(v) => Some(AnnotationValue::Long(v)),
            AnnotationValue::Int(v) => Some(AnnotationValue::Long(i64::from(v))),
            _ => None,
        },
        JType::Float => match value {
            AnnotationValue::Float(bits) => Some(AnnotationValue::Float(bits)),
            AnnotationValue::Int(v) => Some(AnnotationValue::Float((v as f32).to_bits())),
            AnnotationValue::Long(v) => Some(AnnotationValue::Float((v as f32).to_bits())),
            AnnotationValue::Double(bits) => Some(AnnotationValue::Float(
                (f64::from_bits(bits) as f32).to_bits(),
            )),
            _ => None,
        },
        JType::Double => match value {
            AnnotationValue::Double(bits) => Some(AnnotationValue::Double(bits)),
            AnnotationValue::Float(bits) => Some(AnnotationValue::Double(
                f64::from(f32::from_bits(bits)).to_bits(),
            )),
            AnnotationValue::Int(v) => Some(AnnotationValue::Double((f64::from(v)).to_bits())),
            AnnotationValue::Long(v) => Some(AnnotationValue::Double((v as f64).to_bits())),
            _ => None,
        },
        JType::Array(element) => match value {
            AnnotationValue::Array(values) => Some(AnnotationValue::Array(
                values
                    .into_iter()
                    .filter_map(|item| coerce_annotation_value(item, element))
                    .collect(),
            )),
            _ => None,
        },
        _ => Some(value),
    }
}
pub(crate) fn eval_annotation_expr(
    expr: &Expr,
    ctx: &ExtractContext<'_>,
) -> Option<AnnotationValue> {
    match expr {
        Expr::BoolLit(value, _) => Some(AnnotationValue::Bool(*value)),
        Expr::CharLit(value, _) => Some(AnnotationValue::Char(*value)),
        Expr::StringLit(value, _) => Some(AnnotationValue::String(value.clone())),
        Expr::IntLit(value, _) => Some(AnnotationValue::Int(*value)),
        Expr::LongLit(value, _) => Some(AnnotationValue::Long(*value)),
        Expr::FloatLit(bits, _) => Some(AnnotationValue::Float(*bits)),
        Expr::DoubleLit(bits, _) => Some(AnnotationValue::Double(*bits)),
        Expr::ClassLit { ty, .. } => Some(AnnotationValue::Class(class_literal_class_name(ty))),
        Expr::Name(name, _) => {
            let owner = annotation_enum_owner(name, ctx)?;
            Some(AnnotationValue::Enum(format!("L{owner};"), name.clone()))
        }
        Expr::Field { receiver, name, .. } => {
            let dotted = dotted_expr_name(receiver)?;
            let internal = ctx.resolver.resolve_name(&dotted);
            Some(AnnotationValue::Enum(format!("L{internal};"), name.clone()))
        }
        Expr::Unary { op, expr, .. } => {
            if expr_is_double(expr) && matches!(op, UnaryOp::Plus | UnaryOp::Minus) {
                let value = eval_double(expr)?;
                let value = if matches!(op, UnaryOp::Minus) {
                    -value
                } else {
                    value
                };
                return Some(AnnotationValue::Double(value.to_bits()));
            }
            if expr_is_float(expr) && matches!(op, UnaryOp::Plus | UnaryOp::Minus) {
                let value = eval_float(expr)?;
                let value = if matches!(op, UnaryOp::Minus) {
                    -value
                } else {
                    value
                };
                return Some(AnnotationValue::Float(value.to_bits()));
            }
            let value = eval_int(expr)?;
            let value = match op {
                UnaryOp::Plus => value,
                UnaryOp::Minus => value.wrapping_neg(),
                UnaryOp::BitNot => !value,
                UnaryOp::Not => i64::from(value == 0),
                _ => return None,
            };
            if expr_has_long(expr) {
                Some(AnnotationValue::Long(value))
            } else {
                Some(AnnotationValue::Int(value as i32))
            }
        }
        Expr::ArrayInit { elements, .. } => Some(AnnotationValue::Array(
            elements
                .iter()
                .filter_map(|element| eval_annotation_expr(element, ctx))
                .collect(),
        )),
        Expr::Binary { op, lhs, rhs, .. } if *op == BinOp::Add => {
            if let Some(value) = eval_string(expr) {
                return Some(AnnotationValue::String(value));
            }
            if expr_is_double(expr) {
                let value = eval_double(expr)?;
                return Some(AnnotationValue::Double(value.to_bits()));
            }
            if expr_is_float(expr) {
                let value = eval_float(expr)?;
                return Some(AnnotationValue::Float(value.to_bits()));
            }
            let value = eval_int(expr)?;
            if expr_has_long(expr) {
                Some(AnnotationValue::Long(value))
            } else {
                Some(AnnotationValue::Int(value as i32))
            }
        }
        Expr::Binary { .. } => {
            if expr_is_double(expr) {
                let value = eval_double(expr)?;
                return Some(AnnotationValue::Double(value.to_bits()));
            }
            if expr_is_float(expr) {
                let value = eval_float(expr)?;
                return Some(AnnotationValue::Float(value.to_bits()));
            }
            let value = eval_int(expr)?;
            if expr_has_long(expr) {
                Some(AnnotationValue::Long(value))
            } else {
                Some(AnnotationValue::Int(value as i32))
            }
        }
        Expr::Cast { ty, expr, .. } => {
            let inner = eval_annotation_expr(expr, ctx)?;
            match ty {
                JType::Int | JType::Short | JType::Byte | JType::Char => match inner {
                    AnnotationValue::Int(v) => Some(AnnotationValue::Int(v)),
                    AnnotationValue::Char(v) => Some(AnnotationValue::Int(i32::from(v))),
                    AnnotationValue::Long(v) => Some(AnnotationValue::Int(v as i32)),
                    _ => None,
                },
                _ => Some(inner),
            }
        }
        _ => None,
    }
}
pub(crate) fn extract_annotation_default(
    node: &SyntaxNode,
    return_ty: &JType,
    ctx: &mut ExtractContext<'_>,
) -> Option<AnnotationValue> {
    // Parser stores the default value after `default` as an Annotation, Expr,
    // or ArrayInit child following the `default` keyword. Find the last such
    // child after the parameter list.
    let mut found_default = false;
    for child in node.children() {
        if let Some(token) = child.as_token() {
            if token.kind() == SyntaxKind::KwDefault {
                found_default = true;
            }
            continue;
        }
        if !found_default {
            continue;
        }
        let Some(inner) = child.as_node() else {
            continue;
        };
        match inner.kind() {
            SyntaxKind::Annotation => {
                return extract_annotation_decl(inner, ctx).map(AnnotationValue::Annotation);
            }
            SyntaxKind::ArrayInit => {
                let value = AnnotationValue::Array(extract_annotation_array(inner, ctx));
                return coerce_annotation_value(value, return_ty);
            }
            SyntaxKind::Expr => {
                let value =
                    extract_expr(inner, ctx).and_then(|expr| eval_annotation_expr(&expr, ctx))?;
                return coerce_annotation_value(value, return_ty);
            }
            _ => {}
        }
        break;
    }
    None
}
