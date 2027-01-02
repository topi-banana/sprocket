use super::*;

/// Lightweight expression type used by constant folding and scope binding.
pub fn simple_local_type(expr: &Expr) -> JType {
    match expr {
        Expr::IntLit(..) => JType::Int,
        Expr::LongLit(..) => JType::Long,
        Expr::FloatLit(..) => JType::Float,
        Expr::DoubleLit(..) => JType::Double,
        Expr::CharLit(..) => JType::Char,
        Expr::BoolLit(..) => JType::Boolean,
        Expr::StringLit(..) => JType::Object("java/lang/String".into()),
        Expr::New { type_name, .. } => JType::Object(type_name.clone()),
        Expr::NullLit(..) => JType::Object("java/lang/Object".into()),
        _ => JType::Object("java/lang/Object".into()),
    }
}
