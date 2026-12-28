use super::*;

pub(crate) fn find_class<'a>(classes: &'a [ClassDecl], name: &str) -> Option<&'a ClassDecl> {
    classes.iter().find(|class| class.internal_name == name)
}

pub(crate) fn is_subtype(sub: &JType, sup: &JType, classes: &[ClassDecl]) -> bool {
    if sub == sup {
        return true;
    }
    match (sub, sup) {
        (JType::Object(_), JType::Object(name)) if name == "java/lang/Object" => true,
        (JType::Array(_), JType::Object(name)) => {
            name == "java/lang/Object"
                || name == "java/lang/Cloneable"
                || name == "java/io/Serializable"
        }
        (JType::Object(name), JType::Object(sup_name)) => {
            let mut stack = alloc::vec![name.clone()];
            let mut guard = 0;
            while let Some(current_name) = stack.pop() {
                guard += 1;
                if guard > 1000 {
                    break;
                }
                if &current_name == sup_name {
                    return true;
                }
                if let Some(class) = find_class(classes, &current_name) {
                    if &class.super_name != "java/lang/Object" {
                        stack.push(class.super_name.clone());
                    } else if sup_name == "java/lang/Object" {
                        return true;
                    }
                    stack.extend(class.interfaces.iter().cloned());
                } else if let Some(info) = crate::jdk_lookup::class_info(&current_name) {
                    if !info.super_name.is_empty() {
                        stack.push(info.super_name.to_string());
                    }
                    stack.extend(info.interfaces.iter().map(|item| (*item).to_string()));
                }
            }
            false
        }
        (JType::Array(a), JType::Array(b)) => is_subtype(a, b, classes),
        (JType::Null, other) => other.is_reference(),
        (JType::Byte, JType::Short | JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Int, JType::Long | JType::Float | JType::Double)
        | (JType::Long, JType::Float | JType::Double)
        | (JType::Float, JType::Double) => true,
        _ => false,
    }
}

pub(crate) fn collect_interface_methods(
    interface_name: &str,
    classes: &[ClassDecl],
    out: &mut Vec<MethodDecl>,
    visited: &mut Vec<String>,
) {
    if visited.contains(&interface_name.to_string()) {
        return;
    }
    visited.push(interface_name.to_string());
    if let Some(interface) = find_class(classes, interface_name) {
        for method in &interface.methods {
            if !method.is_constructor && method.flags & ACC_STATIC == 0 {
                out.push(method.clone());
            }
        }
        for parent in &interface.interfaces {
            collect_interface_methods(parent, classes, out, visited);
        }
        return;
    }
    if let Some(info) = crate::jdk_lookup::class_info(interface_name) {
        let mut sigs: Vec<&crate::jdk_lookup::MethodSig> =
            crate::jdk_lookup::methods_of(interface_name).collect();
        sigs.sort_by_key(|sig| sig.order);
        for sig in sigs {
            if sig.name != "<init>" && !sig.is_static {
                out.push(jdk_method_decl(sig));
            }
        }
        for parent in info.interfaces {
            collect_interface_methods(parent, classes, out, visited);
        }
    }
}

pub(crate) fn jdk_method_decl(sig: &crate::jdk_lookup::MethodSig) -> MethodDecl {
    let mut flags: u16 = if sig.is_static { ACC_STATIC } else { 0x0001 };
    if sig.is_abstract {
        flags |= 0x0400;
    }
    let params = jtypes_from_descriptor(sig.params)
        .into_iter()
        .map(|ty| Param {
            name: String::new(),
            ty,
            synthetic: true,
            synthetic_flags: 0x1000,
            param_flags: 0,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
        })
        .collect();
    let throws = sig
        .throws
        .split(',')
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .collect();
    let descriptor = format!("({}){}", sig.params, sig.ret);
    MethodDecl {
        name: sig.name.to_string(),
        flags,
        return_ty: jtype_from_descriptor(sig.ret),
        params,
        body: None,
        line: 0,
        closing_line: 0,
        is_constructor: sig.name == "<init>",
        synthetic_default: false,
        signature: crate::jdk_generic::method_signature(sig.owner, sig.name, &descriptor)
            .map(ToString::to_string),
        descriptor,
        throws,
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: None,
        accessor: None,
    }
}
