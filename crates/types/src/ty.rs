use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::fmt;

/// Java type inferred by the checker.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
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
    String,
    Class(String),
    Array(Box<Ty>),
    Unknown,
}

impl Ty {
    #[must_use]
    pub const fn is_numeric(&self) -> bool {
        matches!(
            self,
            Self::Byte
                | Self::Short
                | Self::Char
                | Self::Int
                | Self::Long
                | Self::Float
                | Self::Double
        )
    }

    #[must_use]
    pub const fn is_integral(&self) -> bool {
        matches!(
            self,
            Self::Byte | Self::Short | Self::Char | Self::Int | Self::Long
        )
    }

    #[must_use]
    pub fn is_reference(&self) -> bool {
        matches!(
            self,
            Self::String | Self::Class(_) | Self::Array(_) | Self::Null
        )
    }

    #[must_use]
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown)
    }

    #[must_use]
    pub fn display_name(&self) -> String {
        match self {
            Self::Void => "void".into(),
            Self::Boolean => "boolean".into(),
            Self::Byte => "byte".into(),
            Self::Short => "short".into(),
            Self::Char => "char".into(),
            Self::Int => "int".into(),
            Self::Long => "long".into(),
            Self::Float => "float".into(),
            Self::Double => "double".into(),
            Self::Null => "null".into(),
            Self::String => "String".into(),
            Self::Class(name) => name.clone(),
            Self::Array(element) => format!("{}[]", element.display_name()),
            Self::Unknown => "unknown".into(),
        }
    }

    #[must_use]
    pub fn numeric_rank(&self) -> Option<u8> {
        Some(match self {
            Self::Byte => 1,
            Self::Short => 2,
            Self::Char => 2,
            Self::Int => 3,
            Self::Long => 4,
            Self::Float => 5,
            Self::Double => 6,
            _ => return None,
        })
    }

    #[must_use]
    pub fn is_boolean(&self) -> bool {
        matches!(self, Self::Boolean)
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display_name())
    }
}
