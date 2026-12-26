use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum JType {
    Void,
    Boolean,
    Byte,
    Short,
    Char,
    Int,
    Long,
    Float,
    Double,
    Null,
    Object(String),
    Array(Box<JType>),
}

impl JType {
    pub(crate) fn descriptor(&self) -> String {
        match self {
            Self::Void => "V".into(),
            Self::Boolean => "Z".into(),
            Self::Byte => "B".into(),
            Self::Short => "S".into(),
            Self::Char => "C".into(),
            Self::Int => "I".into(),
            Self::Long => "J".into(),
            Self::Float => "F".into(),
            Self::Double => "D".into(),
            Self::Null => "Ljava/lang/Object;".into(),
            Self::Object(name) => format!("L{name};"),
            Self::Array(element) => format!("[{}", element.descriptor()),
        }
    }

    pub(crate) const fn slots(&self) -> u16 {
        match self {
            Self::Long | Self::Double => 2,
            _ => 1,
        }
    }

    pub(crate) const fn is_int_like(&self) -> bool {
        matches!(
            self,
            Self::Boolean | Self::Byte | Self::Short | Self::Char | Self::Int
        )
    }

    pub(crate) const fn is_wide(&self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }

    pub(crate) const fn is_reference(&self) -> bool {
        matches!(self, Self::Object(_) | Self::Array(_) | Self::Null)
    }

    pub(crate) fn class_name(&self) -> Option<&str> {
        match self {
            Self::Object(name) => Some(name),
            _ => None,
        }
    }
}
#[derive(Debug, Clone)]
pub(crate) enum ConstValue {
    Integer(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    String(String),
}
#[derive(Debug, Clone)]
pub(crate) enum AnnotationValue {
    Int(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    Char(u16),
    Bool(bool),
    String(String),
    Class(String),
    Enum(String, String),
    Annotation(AnnotationDecl),
    Array(Vec<AnnotationValue>),
}
#[derive(Debug, Clone)]
pub(crate) struct AnnotationDecl {
    pub descriptor: String,
    pub values: Vec<(String, AnnotationValue)>,
}
