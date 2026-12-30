#![allow(clippy::all, clippy::pedantic)]

pub(crate) struct MethodSig {
    pub owner: &'static str,
    pub name: &'static str,
    pub params: &'static str,
    pub ret: &'static str,
    pub is_static: bool,
    pub is_interface: bool,
    pub is_varargs: bool,
    pub is_generic: bool,
    pub is_abstract: bool,
    pub throws: &'static str,
    pub order: u16,
}

pub(crate) struct FieldSig {
    pub owner: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub is_static: bool,
    pub constant: Option<FieldConstant>,
}

pub(crate) enum FieldConstant {
    Int(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    String(&'static str),
}

pub(crate) struct ClassInfo {
    pub simple: &'static str,
    pub internal: &'static str,
    pub package: &'static str,
    pub super_name: &'static str,
    pub interfaces: &'static [&'static str],
    pub is_interface: bool,
    #[allow(dead_code)]
    pub is_annotation: bool,
    pub inner_outer: &'static str,
    pub inner_name: &'static str,
    pub inner_flags: u16,
}
