use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::model::JType;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum GType {
    Void,
    Primitive(JType),
    #[default]
    Null,
    Object {
        name: String,
        args: Vec<GType>,
    },
    Array(Box<GType>),
    TypeVar(String),
    Wildcard {
        upper: Box<GType>,
        lower: Option<Box<GType>>,
    },
    Intersection(Vec<GType>),
}

impl GType {
    pub(crate) fn object(name: &str) -> Self {
        Self::Object {
            name: name.to_string(),
            args: Vec::new(),
        }
    }

    pub(crate) fn object_with_args(name: &str, args: Vec<GType>) -> Self {
        Self::Object {
            name: name.to_string(),
            args,
        }
    }

    pub(crate) fn wildcard_extends(upper: GType) -> Self {
        Self::Wildcard {
            upper: Box::new(upper),
            lower: None,
        }
    }

    pub(crate) fn wildcard_super(lower: GType) -> Self {
        Self::Wildcard {
            upper: Box::new(Self::object("java/lang/Object")),
            lower: Some(Box::new(lower)),
        }
    }

    pub(crate) fn from_jtype(ty: &JType) -> Self {
        match ty {
            JType::Void => Self::Void,
            JType::Null => Self::Null,
            JType::Boolean
            | JType::Byte
            | JType::Short
            | JType::Char
            | JType::Int
            | JType::Long
            | JType::Float
            | JType::Double => Self::Primitive(ty.clone()),
            JType::Object(name) => Self::object(name),
            JType::Array(element) => Self::Array(Box::new(Self::from_jtype(element))),
        }
    }

    pub(crate) fn is_reference(&self) -> bool {
        matches!(
            self,
            Self::Object { .. }
                | Self::Array(_)
                | Self::Null
                | Self::TypeVar(_)
                | Self::Wildcard { .. }
                | Self::Intersection(_)
        )
    }

    pub(crate) fn erase(&self, bounds: &BTreeMap<String, GType>) -> JType {
        self.erase_depth(bounds, 0)
    }

    fn erase_depth(&self, bounds: &BTreeMap<String, GType>, depth: usize) -> JType {
        if depth > 32 {
            return JType::Object("java/lang/Object".into());
        }
        match self {
            Self::Void => JType::Void,
            Self::Primitive(ty) => ty.clone(),
            Self::Null => JType::Null,
            Self::Object { name, .. } => JType::Object(name.clone()),
            Self::Array(element) => JType::Array(Box::new(element.erase_depth(bounds, depth + 1))),
            Self::TypeVar(name) => match bounds.get(name) {
                Some(bound) => bound.erase_depth(bounds, depth + 1),
                None => JType::Object("java/lang/Object".into()),
            },
            Self::Wildcard { upper, .. } => {
                if let Self::Array(element) = upper.as_ref() {
                    if matches!(element.as_ref(), Self::Primitive(_)) {
                        return JType::Object("java/io/Serializable".into());
                    }
                }
                upper.erase_depth(bounds, depth + 1)
            }
            Self::Intersection(intersection_bounds) => intersection_bounds.first().map_or_else(
                || JType::Object("java/lang/Object".into()),
                |first| first.erase_depth(bounds, depth + 1),
            ),
        }
    }

    pub(crate) fn substitute(&self, map: &BTreeMap<String, GType>) -> GType {
        self.substitute_depth(map, 0)
    }

    fn substitute_depth(&self, map: &BTreeMap<String, GType>, depth: usize) -> GType {
        if depth > 32 {
            return self.clone();
        }
        match self {
            Self::TypeVar(name) => map
                .get(name)
                .map(|ty| ty.substitute_depth(map, depth + 1))
                .unwrap_or_else(|| self.clone()),
            Self::Object { name, args } => Self::Object {
                name: name.clone(),
                args: args
                    .iter()
                    .map(|arg| arg.substitute_depth(map, depth + 1))
                    .collect(),
            },
            Self::Array(element) => Self::Array(Box::new(element.substitute_depth(map, depth + 1))),
            Self::Wildcard { upper, lower } => Self::Wildcard {
                upper: Box::new(upper.substitute_depth(map, depth + 1)),
                lower: lower
                    .as_ref()
                    .map(|lower| Box::new(lower.substitute_depth(map, depth + 1))),
            },
            Self::Intersection(bounds) => Self::Intersection(
                bounds
                    .iter()
                    .map(|bound| bound.substitute_depth(map, depth + 1))
                    .collect(),
            ),
            _ => self.clone(),
        }
    }
}
