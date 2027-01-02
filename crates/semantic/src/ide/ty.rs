use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::fmt;

use crate::model::{JType, jtype_from_descriptor};

/// Java type inferred by the shared semantic frontend.
///
/// Named classes use canonical JVM-style internal names (for example
/// `java/lang/Integer` or `demo/Outer$Inner`). Use [`Ty::display_name`] for a
/// human-readable Java spelling. `java.lang.String` is represented by the
/// dedicated [`Ty::String`] variant for backwards compatibility with the
/// original type checker API.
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
            Self::Class(name) => display_class_name(name),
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

    /// Convert a compiler-facing [`JType`] into the IDE type model.
    #[must_use]
    pub fn from_jtype(ty: &JType) -> Self {
        match ty {
            JType::Void => Self::Void,
            JType::Boolean => Self::Boolean,
            JType::Byte => Self::Byte,
            JType::Short => Self::Short,
            JType::Char => Self::Char,
            JType::Int => Self::Int,
            JType::Long => Self::Long,
            JType::Float => Self::Float,
            JType::Double => Self::Double,
            JType::Null => Self::Null,
            JType::Object(name) if name == "java/lang/String" => Self::String,
            JType::Object(name) => Self::Class(name.clone()),
            JType::Array(element) => Self::Array(Box::new(Self::from_jtype(element))),
        }
    }

    /// Convert a JVM descriptor into the IDE type model.
    #[must_use]
    pub fn from_descriptor(descriptor: &str) -> Self {
        Self::from_jtype(&jtype_from_descriptor(descriptor))
    }

    /// Convert into the compiler-facing [`JType`], if the type is known.
    #[must_use]
    pub fn to_jtype(&self) -> Option<JType> {
        Some(match self {
            Self::Void => JType::Void,
            Self::Boolean => JType::Boolean,
            Self::Byte => JType::Byte,
            Self::Short => JType::Short,
            Self::Char => JType::Char,
            Self::Int => JType::Int,
            Self::Long => JType::Long,
            Self::Float => JType::Float,
            Self::Double => JType::Double,
            Self::Null => JType::Null,
            Self::String => JType::Object("java/lang/String".into()),
            Self::Class(name) => JType::Object(name.clone()),
            Self::Array(element) => JType::Array(Box::new(element.to_jtype()?)),
            Self::Unknown => return None,
        })
    }

    /// Canonical internal class name for class-like values.
    #[must_use]
    pub fn internal_name(&self) -> Option<&str> {
        match self {
            Self::String => Some("java/lang/String"),
            Self::Class(name) => Some(name),
            _ => None,
        }
    }
}

fn display_class_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch == '/' || ch == '$' {
            out.push('.');
        } else {
            out.push(ch);
        }
    }
    out
}

impl fmt::Display for Ty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display_name())
    }
}
