use super::*;

#[derive(Debug, Clone)]
pub(crate) enum SuperSiteKind {
    FieldGet,
    FieldSet,
    FieldBinary(AssignOp),
    FieldUnary { op: UnaryOp },
    MethodCall { arg_count: usize },
}

#[derive(Debug, Clone)]
pub(crate) struct SuperAccessSite {
    pub(crate) class: String,
    pub(crate) target: String,
    pub(crate) name: String,
    pub(crate) kind: SuperSiteKind,
    pub(crate) site_id: u32,
}

pub(crate) fn make_method_desc(params: &[JType], return_ty: &JType) -> String {
    let mut desc = String::from("(");
    for param in params {
        desc.push_str(&param.descriptor());
    }
    desc.push(')');
    desc.push_str(&return_ty.descriptor());
    desc
}

pub(crate) fn access_assign_code(ty: JType, op: AssignOp) -> Option<u8> {
    if matches!(
        op,
        AssignOp::ShlAssign | AssignOp::ShrAssign | AssignOp::UshrAssign
    ) {
        return None;
    }
    if op == AssignOp::AddAssign
        && matches!(ty, JType::Object(ref name) if name == "java/lang/String")
    {
        return None;
    }
    let base = match ty {
        JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => 0i32,
        JType::Long => 1,
        JType::Float => 2,
        JType::Double => 3,
        _ => return None,
    };
    let code = match op {
        AssignOp::Assign => 2,
        AssignOp::AddAssign => 12 + base * 2,
        AssignOp::SubAssign => (100 - 96) * 2 + 12 + base * 2,
        AssignOp::MulAssign => (104 - 96) * 2 + 12 + base * 2,
        AssignOp::DivAssign => (108 - 96) * 2 + 12 + base * 2,
        AssignOp::RemAssign => (112 - 96) * 2 + 12 + base * 2,
        AssignOp::AndAssign if base <= 1 => (126 - 96) * 2 + 12 + base * 2,
        AssignOp::OrAssign if base <= 1 => (128 - 96) * 2 + 12 + base * 2,
        AssignOp::XorAssign if base <= 1 => (130 - 96) * 2 + 12 + base * 2,
        _ => return None,
    };
    let code = code + 1;
    if code > 99 { None } else { Some(code as u8) }
}
