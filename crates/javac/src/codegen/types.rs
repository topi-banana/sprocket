use super::*;

/// Verification type used for stack maps and stack tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VType {
    Top,
    Int,
    Float,
    Double,
    Long,
    Null,
    UninitializedThis,
    Uninitialized(u16),
    Object(String),
}

impl VType {
    pub(crate) fn from_jtype(ty: &JType) -> Self {
        match ty {
            JType::Void => Self::Top,
            JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => Self::Int,
            JType::Long => Self::Long,
            JType::Float => Self::Float,
            JType::Double => Self::Double,
            JType::Null => Self::Null,
            JType::Object(name) => Self::Object(name.clone()),
            JType::Array(_) => Self::Object(ty.descriptor()),
        }
    }

    pub(crate) const fn slots(&self) -> u16 {
        match self {
            Self::Long | Self::Double => 2,
            _ => 1,
        }
    }
}

pub(crate) fn vtype_to_jtype(ty: &VType) -> JType {
    match ty {
        VType::Object(name) => {
            if name.starts_with('[') {
                jtype_from_descriptor(name)
            } else {
                JType::Object(name.clone())
            }
        }
        VType::Int => JType::Int,
        VType::Long => JType::Long,
        VType::Float => JType::Float,
        VType::Double => JType::Double,
        VType::Null => JType::Null,
        VType::UninitializedThis | VType::Uninitialized(_) | VType::Top => {
            JType::Object("java/lang/Object".into())
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StackMapFrame {
    pub offset: u16,
    pub locals: Vec<VType>,
    pub stack: Vec<VType>,
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledLocalVar {
    pub name: String,
    pub descriptor: String,
    pub start: u16,
    pub length: u16,
    pub slot: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BootstrapMethod {
    StringConcat { recipe: String },
    TypeSwitch { args: alloc::vec::Vec<String> },
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledMethod {
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    pub line_table: Vec<(u16, u16)>,
    pub local_vars: Vec<CompiledLocalVar>,
    pub frames: Vec<StackMapFrame>,
    pub param_names: Vec<String>,
    pub initial_locals: Vec<VType>,
    pub signature: Option<String>,
    pub throws: Vec<String>,
    pub annotations: Vec<sprocket_semantic::model::AnnotationDecl>,
    pub invisible_annotations: Vec<sprocket_semantic::model::AnnotationDecl>,
    pub deprecated: bool,
    pub annotation_default: Option<sprocket_semantic::model::AnnotationValue>,
    pub param_synthetic: Vec<bool>,
    pub param_synthetic_flags: Vec<u16>,
    pub param_flags: Vec<u16>,
    pub param_annotations: Vec<Vec<sprocket_semantic::model::AnnotationDecl>>,
    pub param_invisible_annotations: Vec<Vec<sprocket_semantic::model::AnnotationDecl>>,
    pub exception_table: Vec<(u16, u16, u16, u16)>,
}
