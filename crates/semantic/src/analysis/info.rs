use super::*;

/// Resolved field metadata shared by analyses and code generation.
#[derive(Debug, Clone)]
pub struct FieldInfo {
    pub owner: String,
    pub name: String,
    pub ty: JType,
    pub flags: u16,
    pub constant: Option<ConstValue>,
}

/// Resolved method or constructor metadata.
#[derive(Debug, Clone)]
pub struct MethodInfo {
    pub owner: String,
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub return_ty: JType,
    pub params: Vec<JType>,
    pub varargs_generic: bool,
    #[allow(dead_code)]
    pub is_constructor: bool,
}
