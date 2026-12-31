use super::*;

pub(crate) fn jdk_constant_field(owner: &str, name: &str) -> Option<(JType, ConstValue)> {
    match (owner, name) {
        ("java/lang/Math", "PI") => Some((
            JType::Double,
            ConstValue::Double(core::f64::consts::PI.to_bits()),
        )),
        ("java/lang/Math", "E") => Some((
            JType::Double,
            ConstValue::Double(core::f64::consts::E.to_bits()),
        )),
        ("java/lang/Integer", "MAX_VALUE") => Some((JType::Int, ConstValue::Integer(i32::MAX))),
        ("java/lang/Integer", "MIN_VALUE") => Some((JType::Int, ConstValue::Integer(i32::MIN))),
        ("java/lang/Integer", "SIZE") => Some((JType::Int, ConstValue::Integer(32))),
        ("java/lang/Integer", "BYTES") => Some((JType::Int, ConstValue::Integer(4))),
        ("java/lang/Long", "MAX_VALUE") => Some((JType::Long, ConstValue::Long(i64::MAX))),
        ("java/lang/Long", "MIN_VALUE") => Some((JType::Long, ConstValue::Long(i64::MIN))),
        ("java/lang/Long", "SIZE") => Some((JType::Int, ConstValue::Integer(64))),
        ("java/lang/Long", "BYTES") => Some((JType::Int, ConstValue::Integer(8))),
        ("java/lang/Short", "MAX_VALUE") => Some((JType::Short, ConstValue::Integer(32767))),
        ("java/lang/Short", "MIN_VALUE") => Some((JType::Short, ConstValue::Integer(-32768))),
        ("java/lang/Short", "SIZE") => Some((JType::Int, ConstValue::Integer(16))),
        ("java/lang/Short", "BYTES") => Some((JType::Int, ConstValue::Integer(2))),
        ("java/lang/Byte", "MAX_VALUE") => Some((JType::Byte, ConstValue::Integer(127))),
        ("java/lang/Byte", "MIN_VALUE") => Some((JType::Byte, ConstValue::Integer(-128))),
        ("java/lang/Byte", "SIZE") => Some((JType::Int, ConstValue::Integer(8))),
        ("java/lang/Byte", "BYTES") => Some((JType::Int, ConstValue::Integer(1))),
        ("java/lang/Character", "MAX_VALUE") => Some((JType::Char, ConstValue::Integer(65535))),
        ("java/lang/Character", "MIN_VALUE") => Some((JType::Char, ConstValue::Integer(0))),
        ("java/lang/Character", "SIZE") => Some((JType::Int, ConstValue::Integer(16))),
        ("java/lang/Character", "BYTES") => Some((JType::Int, ConstValue::Integer(2))),
        ("java/lang/Float", "MAX_VALUE") => {
            Some((JType::Float, ConstValue::Float(f32::MAX.to_bits())))
        }
        ("java/lang/Float", "MIN_VALUE") => {
            Some((JType::Float, ConstValue::Float(f32::from_bits(1).to_bits())))
        }
        ("java/lang/Float", "NaN") => Some((JType::Float, ConstValue::Float(f32::NAN.to_bits()))),
        ("java/lang/Float", "POSITIVE_INFINITY") => {
            Some((JType::Float, ConstValue::Float(f32::INFINITY.to_bits())))
        }
        ("java/lang/Float", "NEGATIVE_INFINITY") => {
            Some((JType::Float, ConstValue::Float(f32::NEG_INFINITY.to_bits())))
        }
        ("java/lang/Double", "MAX_VALUE") => {
            Some((JType::Double, ConstValue::Double(f64::MAX.to_bits())))
        }
        ("java/lang/Double", "MIN_VALUE") => Some((
            JType::Double,
            ConstValue::Double(f64::from_bits(1).to_bits()),
        )),
        ("java/lang/Double", "NaN") => {
            Some((JType::Double, ConstValue::Double(f64::NAN.to_bits())))
        }
        ("java/lang/Double", "POSITIVE_INFINITY") => {
            Some((JType::Double, ConstValue::Double(f64::INFINITY.to_bits())))
        }
        ("java/lang/Double", "NEGATIVE_INFINITY") => Some((
            JType::Double,
            ConstValue::Double(f64::NEG_INFINITY.to_bits()),
        )),
        _ => None,
    }
}

pub(crate) fn field_from_jdk(
    sig: &'static sprocket_jdk::table::FieldSig,
    owner: &str,
) -> FieldInfo {
    let ty = jtype_from_descriptor(sig.desc);
    let constant = match &sig.constant {
        Some(sprocket_jdk::table::FieldConstant::Int(value)) => Some(ConstValue::Integer(*value)),
        Some(sprocket_jdk::table::FieldConstant::Long(value)) => Some(ConstValue::Long(*value)),
        Some(sprocket_jdk::table::FieldConstant::Float(bits)) => Some(ConstValue::Float(*bits)),
        Some(sprocket_jdk::table::FieldConstant::Double(bits)) => Some(ConstValue::Double(*bits)),
        Some(sprocket_jdk::table::FieldConstant::String(value)) => {
            Some(ConstValue::String((*value).to_string()))
        }
        None => None,
    };
    let mut flags = 0u16;
    if sig.is_static {
        flags |= ACC_STATIC;
    }
    if constant.is_some() {
        flags |= 0x0010;
    }
    FieldInfo {
        owner: owner.to_string(),
        name: sig.name.to_string(),
        ty,
        flags,
        constant,
    }
}

pub(crate) fn resolve_field_in_hierarchy(
    program: &Program,
    start: &str,
    name: &str,
) -> Option<FieldInfo> {
    let mut visited: Vec<String> = Vec::new();
    let mut stack: Vec<String> = alloc::vec![start.to_string()];
    while let Some(current) = stack.pop() {
        if visited.iter().any(|entry| entry == &current) {
            continue;
        }
        visited.push(current.clone());
        if let Some(class) = program.class_by_internal(&current) {
            if let Some(field) = class.fields.iter().find(|field| field.name == name) {
                if current == start || field.flags & ACC_PRIVATE == 0 {
                    return Some(FieldInfo {
                        owner: class.internal_name.clone(),
                        name: field.name.clone(),
                        ty: field.ty.clone(),
                        flags: field.flags,
                        constant: field.constant.clone(),
                    });
                }
                return None;
            }
            for interface in class.interfaces.iter().rev() {
                stack.push(interface.clone());
            }
            if !class.super_name.is_empty() {
                stack.push(class.super_name.clone());
            }
        } else if let Some(info) = sprocket_jdk::class_info(&current) {
            if let Some(sig) = sprocket_jdk::find_field(&current, name) {
                return Some(field_from_jdk(sig, &current));
            }
            for interface in info.interfaces.iter().rev() {
                stack.push((*interface).to_string());
            }
            if !info.super_name.is_empty() {
                stack.push(info.super_name.to_string());
            }
        }
    }
    None
}

pub(crate) fn external_field_info(
    program: &Program,
    owner: &str,
    name: &str,
    is_static: bool,
) -> Option<FieldInfo> {
    if let Some((ty, constant)) = jdk_constant_field(owner, name) {
        return Some(FieldInfo {
            owner: owner.to_string(),
            name: name.to_string(),
            ty,
            flags: ACC_STATIC | 0x0010,
            constant: Some(constant),
        });
    }
    let mut field = resolve_field_in_hierarchy(program, owner, name)?;
    if is_static {
        field.flags |= ACC_STATIC;
    }
    Some(field)
}
