use super::*;

pub(crate) fn java_string_hash(value: &str) -> i32 {
    let mut hash: i32 = 0;
    for unit in value.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    hash
}

pub(crate) fn enum_case_constant_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(name, _) => Some(name.clone()),
        Expr::Field { name, .. } => Some(name.clone()),
        _ => None,
    }
}

pub(crate) fn make_ctor_descriptor(arg_types: &[JType]) -> String {
    let mut descriptor = String::from("(");
    for ty in arg_types {
        descriptor.push_str(&ty.descriptor());
    }
    descriptor.push_str(")V");
    descriptor
}

pub(crate) fn is_string(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "java/lang/String" || name == "String")
}

pub(crate) fn is_string_concat_reference(ty: &JType) -> bool {
    match ty {
        JType::Object(name) => matches!(
            name.as_str(),
            "java/lang/String"
                | "String"
                | "java/lang/Boolean"
                | "java/lang/Byte"
                | "java/lang/Short"
                | "java/lang/Character"
                | "java/lang/Integer"
                | "java/lang/Long"
                | "java/lang/Float"
                | "java/lang/Double"
        ),
        _ => false,
    }
}

pub(crate) fn descriptor_param_count(descriptor: &str) -> usize {
    let inner = descriptor
        .strip_prefix('(')
        .unwrap_or(descriptor)
        .split(')')
        .next()
        .unwrap_or("");
    let bytes = inner.as_bytes();
    let mut index = 0usize;
    let mut count = 0usize;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index] == b'[' {
            index += 1;
        }
        if index < bytes.len() && bytes[index] == b'L' {
            while index < bytes.len() && bytes[index] != b';' {
                index += 1;
            }
            index += 1;
        } else {
            index += 1;
        }
        count += 1;
    }
    count
}

pub(crate) fn is_var_type(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "var")
}
