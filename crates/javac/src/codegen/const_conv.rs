use super::*;

pub(crate) fn const_to_i32_inner(value: &ConstValue) -> Option<i32> {
    match value {
        ConstValue::Integer(value) => Some(*value),
        ConstValue::Long(value) => Some(*value as i32),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits) as i32),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits) as i32),
        ConstValue::String(_) => None,
    }
}

pub(crate) fn const_to_i64(value: &ConstValue) -> Option<i64> {
    match value {
        ConstValue::Integer(value) => Some(i64::from(*value)),
        ConstValue::Long(value) => Some(*value),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits) as i64),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits) as i64),
        ConstValue::String(_) => None,
    }
}

pub(crate) fn const_to_f32(value: &ConstValue) -> Option<f32> {
    match value {
        ConstValue::Integer(value) => Some(*value as f32),
        ConstValue::Long(value) => Some(*value as f32),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits)),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits) as f32),
        ConstValue::String(_) => None,
    }
}

pub(crate) fn const_to_f64(value: &ConstValue) -> Option<f64> {
    match value {
        ConstValue::Integer(value) => Some(f64::from(*value)),
        ConstValue::Long(value) => Some(*value as f64),
        ConstValue::Float(bits) => Some(f64::from(f32::from_bits(*bits))),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits)),
        ConstValue::String(_) => None,
    }
}

pub(crate) fn coerce_integral_i32(value: i32, target: &JType) -> i32 {
    match target {
        JType::Byte => i32::from(value as i8),
        JType::Short => i32::from(value as i16),
        JType::Char => i32::from(value as u16),
        _ => value,
    }
}

pub(crate) fn coerce_const(value: ConstValue, from: &JType, to: &JType) -> Option<ConstValue> {
    if from == to {
        return match (to, value) {
            (JType::Boolean, ConstValue::Integer(value)) => {
                Some(ConstValue::Integer(i32::from(value != 0)))
            }
            (_, value) => Some(value),
        };
    }
    match to {
        JType::Boolean => {
            if *from == JType::Boolean {
                let value = const_to_i32_inner(&value)?;
                Some(ConstValue::Integer(i32::from(value != 0)))
            } else {
                None
            }
        }
        JType::Byte | JType::Short | JType::Char | JType::Int => {
            if !is_numeric_type(from) {
                return None;
            }
            let int_value = match &value {
                ConstValue::Integer(value) => *value,
                ConstValue::Long(value) => *value as i32,
                ConstValue::Float(bits) => f32::from_bits(*bits) as i32,
                ConstValue::Double(bits) => f64::from_bits(*bits) as i32,
                ConstValue::String(_) => return None,
            };
            Some(ConstValue::Integer(coerce_integral_i32(int_value, to)))
        }
        JType::Long => {
            if !is_numeric_type(from) {
                return None;
            }
            Some(ConstValue::Long(match value {
                ConstValue::Integer(value) => i64::from(value),
                ConstValue::Long(value) => value,
                ConstValue::Float(bits) => f32::from_bits(bits) as i64,
                ConstValue::Double(bits) => f64::from_bits(bits) as i64,
                ConstValue::String(_) => return None,
            }))
        }
        JType::Float => {
            if !is_numeric_type(from) {
                return None;
            }
            let converted = match value {
                ConstValue::Integer(value) => value as f32,
                ConstValue::Long(value) => value as f32,
                ConstValue::Float(bits) => f32::from_bits(bits),
                ConstValue::Double(bits) => f64::from_bits(bits) as f32,
                ConstValue::String(_) => return None,
            };
            Some(ConstValue::Float(converted.to_bits()))
        }
        JType::Double => {
            if !is_numeric_type(from) {
                return None;
            }
            let converted = match value {
                ConstValue::Integer(value) => f64::from(value),
                ConstValue::Long(value) => value as f64,
                ConstValue::Float(bits) => f64::from(f32::from_bits(bits)),
                ConstValue::Double(bits) => f64::from_bits(bits),
                ConstValue::String(_) => return None,
            };
            Some(ConstValue::Double(converted.to_bits()))
        }
        JType::Object(name) if name == "java/lang/String" => match value {
            ConstValue::String(value) => Some(ConstValue::String(value)),
            _ if *from == JType::Object("java/lang/String".into()) => match value {
                ConstValue::String(value) => Some(ConstValue::String(value)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn compare_numeric(
    left: &ConstValue,
    right: &ConstValue,
    op: BinOp,
    ty: &JType,
) -> Option<bool> {
    macro_rules! compare {
        ($l:expr, $r:expr) => {
            match op {
                BinOp::Eq => $l == $r,
                BinOp::Ne => $l != $r,
                BinOp::Lt => $l < $r,
                BinOp::Le => $l <= $r,
                BinOp::Gt => $l > $r,
                BinOp::Ge => $l >= $r,
                _ => return None,
            }
        };
    }
    match ty {
        JType::Long => {
            let left = const_to_i64(left)?;
            let right = const_to_i64(right)?;
            Some(compare!(left, right))
        }
        JType::Float => {
            let left = const_to_f32(left)?;
            let right = const_to_f32(right)?;
            Some(compare!(left, right))
        }
        JType::Double => {
            let left = const_to_f64(left)?;
            let right = const_to_f64(right)?;
            Some(compare!(left, right))
        }
        _ => {
            let left = const_to_i32_inner(left)?;
            let right = const_to_i32_inner(right)?;
            Some(compare!(left, right))
        }
    }
}

pub(crate) fn const_display(value: &ConstValue, ty: &JType) -> Option<String> {
    match ty {
        JType::Boolean => {
            let value = const_to_i32_inner(value)? != 0;
            Some(if value { "true" } else { "false" }.to_string())
        }
        JType::Char => {
            let value = const_to_i32_inner(value)? as u32;
            Some(char::from_u32(value).unwrap_or('\u{FFFD}').to_string())
        }
        JType::Byte | JType::Short | JType::Int => Some(const_to_i32_inner(value)?.to_string()),
        JType::Long => Some(const_to_i64(value)?.to_string()),
        JType::Float => Some(format_java_f32(const_to_f32(value)?)),
        JType::Double => Some(format_java_f64(const_to_f64(value)?)),
        JType::Object(name) if name == "java/lang/String" => match value {
            ConstValue::String(value) => Some(value.clone()),
            _ => None,
        },
        _ => None,
    }
}
