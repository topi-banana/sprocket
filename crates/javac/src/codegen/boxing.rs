use super::*;

pub(crate) fn unboxed_type(ty: &JType) -> Option<JType> {
    match ty {
        JType::Boolean
        | JType::Byte
        | JType::Short
        | JType::Char
        | JType::Int
        | JType::Long
        | JType::Float
        | JType::Double => Some(ty.clone()),
        JType::Object(name) => Some(match name.as_str() {
            "java/lang/Boolean" => JType::Boolean,
            "java/lang/Byte" => JType::Byte,
            "java/lang/Short" => JType::Short,
            "java/lang/Character" => JType::Char,
            "java/lang/Integer" => JType::Int,
            "java/lang/Long" => JType::Long,
            "java/lang/Float" => JType::Float,
            "java/lang/Double" => JType::Double,
            _ => return None,
        }),
        _ => None,
    }
}

pub(crate) fn box_if_primitive(ty: &JType) -> JType {
    let name = match ty {
        JType::Boolean => "java/lang/Boolean",
        JType::Byte => "java/lang/Byte",
        JType::Short => "java/lang/Short",
        JType::Char => "java/lang/Character",
        JType::Int => "java/lang/Integer",
        JType::Long => "java/lang/Long",
        JType::Float => "java/lang/Float",
        JType::Double => "java/lang/Double",
        _ => return ty.clone(),
    };
    JType::Object(name.to_string())
}

pub(crate) fn box_gtype(ty: &GType) -> GType {
    match ty {
        GType::Primitive(prim) => GType::from_jtype(&box_if_primitive(prim)),
        other => other.clone(),
    }
}

pub(crate) fn subrange_conditional_type(
    then_prim: &JType,
    else_prim: &JType,
    then_expr: &Expr,
    else_expr: &Expr,
    method_gen: &MethodGen<'_>,
) -> Option<JType> {
    let small = |ty: &JType| matches!(ty, JType::Byte | JType::Short | JType::Char);
    if small(then_prim) && *else_prim == JType::Int {
        let value = method_gen.eval_const_int(else_expr)?;
        if const_fits_subrange(value, then_prim) {
            return Some(then_prim.clone());
        }
    }
    if small(else_prim) && *then_prim == JType::Int {
        let value = method_gen.eval_const_int(then_expr)?;
        if const_fits_subrange(value, else_prim) {
            return Some(else_prim.clone());
        }
    }
    None
}

pub(crate) fn const_fits_subrange(value: i64, ty: &JType) -> bool {
    match ty {
        JType::Byte => (-128..=127).contains(&value),
        JType::Short => (-32768..=32767).contains(&value),
        JType::Char => (0..=65535).contains(&value),
        _ => false,
    }
}

pub(crate) fn is_numeric_type(ty: &JType) -> bool {
    matches!(
        ty,
        JType::Byte
            | JType::Short
            | JType::Char
            | JType::Int
            | JType::Long
            | JType::Float
            | JType::Double
    )
}
