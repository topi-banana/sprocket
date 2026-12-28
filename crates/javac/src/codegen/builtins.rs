use super::*;

pub(crate) fn builtin_print_stream(name: &str, args: &[JType]) -> Option<MethodInfo> {
    if !matches!(name, "println" | "print") {
        return None;
    }
    let (descriptor, params) = if args.is_empty() {
        if name == "println" {
            ("()V".to_string(), Vec::new())
        } else {
            return None;
        }
    } else {
        let arg = &args[0];
        let (param, param_ty) = match arg {
            JType::Boolean => ("(Z)V", JType::Boolean),
            JType::Byte | JType::Short | JType::Int => ("(I)V", JType::Int),
            JType::Char => ("(C)V", JType::Char),
            JType::Long => ("(J)V", JType::Long),
            JType::Float => ("(F)V", JType::Float),
            JType::Double => ("(D)V", JType::Double),
            JType::Object(name) if name == "java/lang/String" => (
                "(Ljava/lang/String;)V",
                JType::Object("java/lang/String".into()),
            ),
            JType::Array(element) if **element == JType::Char => (
                "([C)V",
                JType::Array(Box::new(JType::Char)),
            ),
            _ => (
                "(Ljava/lang/Object;)V",
                JType::Object("java/lang/Object".into()),
            ),
        };
        (param.to_string(), alloc::vec![param_ty])
    };
    Some(MethodInfo {
        owner: "java/io/PrintStream".into(),
        name: name.into(),
        descriptor,
        flags: 0,
        return_ty: JType::Void,
        params,
        varargs_generic: false,
        is_constructor: false,
    })
}

pub(crate) fn builtin_string_method(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let (descriptor, return_ty) = match (name, args.len()) {
        ("length", 0) => ("()I", JType::Int),
        ("charAt", 1) => ("(I)C", JType::Char),
        ("isEmpty", 0) => ("()Z", JType::Boolean),
        ("equals", 1) => ("(Ljava/lang/Object;)Z", JType::Boolean),
        ("equalsIgnoreCase", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("contains", 1) => ("(Ljava/lang/CharSequence;)Z", JType::Boolean),
        ("startsWith", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("endsWith", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("toUpperCase", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("toLowerCase", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("trim", 0) | ("strip", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("toString", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("substring", 1) => (
            "(I)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("substring", 2) => (
            "(II)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("concat", 1) => (
            "(Ljava/lang/String;)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/String".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}

pub(crate) fn builtin_any_object_method(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let (descriptor, return_ty) = match (name, args.len()) {
        ("toString", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("hashCode", 0) => ("()I", JType::Int),
        ("equals", 1) => ("(Ljava/lang/Object;)Z", JType::Boolean),
        ("getClass", 0) => (
            "()Ljava/lang/Class;",
            JType::Object("java/lang/Class".into()),
        ),
        ("clone", 0) => (
            "()Ljava/lang/Object;",
            JType::Object("java/lang/Object".into()),
        ),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/Object".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}

pub(crate) fn builtin_object_method(name: &str, descriptor: &str) -> MethodInfo {
    MethodInfo {
        owner: "java/lang/Object".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty: if name == "toString" {
            JType::Object("java/lang/String".into())
        } else {
            JType::Boolean
        },
        params: Vec::new(),
        varargs_generic: false,
        is_constructor: false,
    }
}

pub(crate) fn builtin_math(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let first = args.first()?;
    let (descriptor, return_ty) = match (name, first) {
        ("abs", JType::Long) => ("(J)J", JType::Long),
        ("abs", JType::Float) => ("(F)F", JType::Float),
        ("abs", JType::Double) => ("(D)D", JType::Double),
        ("abs", _) => ("(I)I", JType::Int),
        ("max" | "min", JType::Long) if args.len() == 2 => ("(JJ)J", JType::Long),
        ("max" | "min", JType::Float) if args.len() == 2 => ("(FF)F", JType::Float),
        ("max" | "min", JType::Double) if args.len() == 2 => ("(DD)D", JType::Double),
        ("max" | "min", _) if args.len() == 2 => ("(II)I", JType::Int),
        ("sqrt", _) => ("(D)D", JType::Double),
        ("pow", _) if args.len() == 2 => ("(DD)D", JType::Double),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/Math".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: ACC_STATIC,
        return_ty,
        params: args.to_vec(),
        varargs_generic: false,
        is_constructor: false,
    })
}
