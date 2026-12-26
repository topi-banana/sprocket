use super::*;

#[derive(Debug, Clone)]
pub(crate) struct FieldDecl {
    pub name: String,
    pub ty: JType,
    pub flags: u16,
    pub constant: Option<ConstValue>,
    pub constant_init: Option<Expr>,
    pub signature: Option<String>,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
    pub deprecated: bool,
}
#[derive(Debug, Clone)]
pub(crate) struct Param {
    pub name: String,
    pub ty: JType,
    pub synthetic: bool,
    pub synthetic_flags: u16,
    pub param_flags: u16,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
}
#[derive(Debug, Clone)]
pub(crate) struct BridgeInfo {
    pub target_owner: String,
    pub target_name: String,
    pub target_desc: String,
    pub target_params: Vec<JType>,
    pub target_return_ty: JType,
    pub return_cast: Option<JType>,
    pub is_special: bool,
}
#[derive(Debug, Clone)]
pub(crate) enum AccessorKind {
    FieldGet,
    FieldAssign,
    FieldBinary(AssignOp),
    FieldIncDec(UnaryOp),
    MethodCall,
}
#[derive(Debug, Clone)]
pub(crate) struct AccessorInfo {
    pub acc_owner: String,
    pub member_owner: String,
    pub member_name: String,
    pub member_desc: String,
    pub member_ty: JType,
    pub member_static: bool,
    pub kind: AccessorKind,
}
#[derive(Debug, Clone)]
pub(crate) struct MethodDecl {
    pub name: String,
    pub flags: u16,
    pub return_ty: JType,
    pub params: Vec<Param>,
    pub body: Option<Block>,
    pub line: u32,
    pub closing_line: u32,
    pub is_constructor: bool,
    pub synthetic_default: bool,
    pub descriptor: String,
    pub signature: Option<String>,
    pub throws: Vec<String>,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
    pub deprecated: bool,
    pub annotation_default: Option<AnnotationValue>,
    pub enum_synthetic: u8,
    pub bridge: Option<BridgeInfo>,
    pub accessor: Option<AccessorInfo>,
}
#[derive(Debug, Clone)]
pub(crate) struct EnumSwitchMapInfo {
    pub enum_name: String,
    pub field_name: String,
    pub constants: Vec<(String, i32)>,
    pub line: u32,
}
#[derive(Debug, Clone)]
pub(crate) struct CaptureVar {
    pub source: String,
    pub field: String,
    pub ty: JType,
    pub origin: String,
    pub distance: u8,
}
#[derive(Debug, Clone)]
pub(crate) struct ClassDecl {
    pub name: String,
    pub internal_name: String,
    pub flags: u16,
    pub super_name: String,
    pub interfaces: Vec<String>,
    pub fields: Vec<FieldDecl>,
    /// Methods and constructors in source order.
    pub methods: Vec<MethodDecl>,
    pub static_init: Vec<InitItem>,
    pub instance_init: Vec<InitItem>,
    pub line: u32,
    pub start_line: u32,
    pub source_file: String,
    pub package: String,
    pub imports: BTreeMap<String, String>,
    pub wildcard_imports: Vec<String>,
    pub declared: BTreeMap<String, String>,
    pub static_imports: BTreeMap<String, String>,
    pub static_wildcard_imports: Vec<String>,
    pub signature: Option<String>,
    pub is_sealed: bool,
    pub permitted_subclasses: Vec<String>,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
    pub deprecated: bool,
    pub outer: Option<String>,
    pub outer_field: Option<String>,
    pub needs_outer_field: bool,
    pub inner_name: Option<String>,
    pub inner_flags: u16,
    pub nest_host: Option<String>,
    pub nest_members: Vec<String>,
    pub enum_constants: Vec<EnumConstantInfo>,
    pub has_assertions: bool,
    pub assertions_disabled_owner: Option<String>,
    pub assertions_status_class: Option<String>,
    pub is_local: bool,
    pub enclosing_method: Option<(String, String, String)>,
    pub enum_switch_maps: Vec<EnumSwitchMapInfo>,
    pub captured_vars: Vec<CaptureVar>,
    pub local_constants: BTreeMap<String, (JType, ConstValue)>,
}
#[derive(Debug, Clone)]
pub(crate) struct EnumConstantInfo {
    pub name: String,
    pub line: u32,
    pub args: Vec<Expr>,
}
