use super::*;

#[derive(Debug, Clone)]
pub(crate) struct QualifiedSuperAccessor {
    pub acc_owner: String,
    pub name: String,
    pub descriptor: String,
    pub params: Vec<JType>,
    pub return_ty: JType,
    pub has_receiver: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct EnumSwitchMapState {
    pub enum_name: String,
    pub field_name: String,
    pub constants: Vec<(String, i32)>,
    pub line: u32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct EnumSwitchHelperState {
    pub class_name: String,
    pub maps: Vec<EnumSwitchMapState>,
}

pub(crate) struct Program {
    pub classes: Vec<ClassDecl>,
    pub index: BTreeMap<String, usize>,
    pub roots: BTreeMap<String, String>,
    pub enum_switches: RefCell<BTreeMap<String, EnumSwitchHelperState>>,
    pub qualified_super_accessors: BTreeMap<u32, Vec<QualifiedSuperAccessor>>,
}
