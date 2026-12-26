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

#[derive(Debug, Clone, Default)]
pub(crate) struct ClassGeneric {
    pub type_params: Vec<(String, GType)>,
    pub bounds: BTreeMap<String, GType>,
    pub super_ty: GType,
    pub interfaces: Vec<GType>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MethodGeneric {
    pub type_params: Vec<(String, GType)>,
    pub bounds: BTreeMap<String, GType>,
    pub params: Vec<GType>,
    pub ret: GType,
}

struct Parser<'a> {
    source: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source: source.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.pos).copied()
    }

    fn expect(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn read_until(&mut self, stops: &[u8]) -> String {
        let start = self.pos;
        while let Some(byte) = self.peek() {
            if stops.contains(&byte) {
                break;
            }
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.source[start..self.pos]).into_owned()
    }

    fn parse_type(&mut self) -> GType {
        match self.peek() {
            Some(b'V') => {
                self.pos += 1;
                GType::Void
            }
            Some(b'Z') => {
                self.pos += 1;
                GType::Primitive(JType::Boolean)
            }
            Some(b'B') => {
                self.pos += 1;
                GType::Primitive(JType::Byte)
            }
            Some(b'S') => {
                self.pos += 1;
                GType::Primitive(JType::Short)
            }
            Some(b'C') => {
                self.pos += 1;
                GType::Primitive(JType::Char)
            }
            Some(b'I') => {
                self.pos += 1;
                GType::Primitive(JType::Int)
            }
            Some(b'J') => {
                self.pos += 1;
                GType::Primitive(JType::Long)
            }
            Some(b'F') => {
                self.pos += 1;
                GType::Primitive(JType::Float)
            }
            Some(b'D') => {
                self.pos += 1;
                GType::Primitive(JType::Double)
            }
            Some(b'[') => {
                self.pos += 1;
                GType::Array(Box::new(self.parse_type()))
            }
            Some(b'T') => {
                self.pos += 1;
                let name = self.read_until(b";");
                self.expect(b';');
                GType::TypeVar(name)
            }
            Some(b'L') => {
                self.pos += 1;
                let mut name = self.read_until(b"<.;");
                let mut args = Vec::new();
                loop {
                    match self.peek() {
                        Some(b'<') => {
                            self.pos += 1;
                            let mut current = Vec::new();
                            while let Some(byte) = self.peek() {
                                if byte == b'>' {
                                    self.pos += 1;
                                    break;
                                }
                                if byte == b'*' {
                                    self.pos += 1;
                                    current.push(GType::wildcard_extends(GType::object(
                                        "java/lang/Object",
                                    )));
                                } else if byte == b'+' {
                                    self.pos += 1;
                                    current.push(GType::wildcard_extends(self.parse_type()));
                                } else if byte == b'-' {
                                    self.pos += 1;
                                    current.push(GType::wildcard_super(self.parse_type()));
                                } else {
                                    current.push(self.parse_type());
                                }
                            }
                            args = current;
                        }
                        Some(b'.') => {
                            self.pos += 1;
                            let segment = self.read_until(b"<.;");
                            name.push('$');
                            name.push_str(&segment);
                            args = Vec::new();
                        }
                        Some(b';') => {
                            self.pos += 1;
                            break;
                        }
                        None => break,
                        _ => break,
                    }
                }
                GType::Object { name, args }
            }
            Some(b'*') => {
                self.pos += 1;
                GType::wildcard_extends(GType::object("java/lang/Object"))
            }
            _ => GType::object("java/lang/Object"),
        }
    }

    fn parse_type_params(&mut self) -> (Vec<(String, GType)>, BTreeMap<String, GType>) {
        let mut params = Vec::new();
        if !self.expect(b'<') {
            return (params, BTreeMap::new());
        }
        let mut pending: Vec<(String, GType)> = Vec::new();
        while let Some(byte) = self.peek() {
            if byte == b'>' {
                self.pos += 1;
                break;
            }
            let name = self.read_until(b":>");
            if !self.expect(b':') {
                break;
            }
            let mut bounds_list: Vec<GType> = Vec::new();
            if self.peek() == Some(b':') {
                while self.peek() == Some(b':') {
                    self.pos += 1;
                    bounds_list.push(self.parse_type());
                }
            } else {
                bounds_list.push(self.parse_type());
                while self.peek() == Some(b':') {
                    self.pos += 1;
                    bounds_list.push(self.parse_type());
                }
            }
            let bound = match bounds_list.len() {
                0 => GType::object("java/lang/Object"),
                1 => bounds_list.remove(0),
                _ => GType::Intersection(bounds_list),
            };
            pending.push((name, bound));
        }
        let mut bounds = BTreeMap::new();
        for (name, _) in &pending {
            bounds.insert(name.clone(), GType::object("java/lang/Object"));
        }
        for (name, bound) in &pending {
            bounds.insert(name.clone(), bound.clone());
        }
        for (name, bound) in pending {
            params.push((name, bound));
        }
        (params, bounds)
    }
}

pub(crate) fn parse_type_signature(signature: &str) -> GType {
    let mut parser = Parser::new(signature);
    parser.parse_type()
}

pub(crate) fn parse_class_signature(signature: &str) -> ClassGeneric {
    let mut parser = Parser::new(signature);
    let (type_params, bounds) = if parser.peek() == Some(b'<') {
        parser.parse_type_params()
    } else {
        (Vec::new(), BTreeMap::new())
    };
    let super_ty = parser.parse_type();
    let mut interfaces = Vec::new();
    while parser.pos < parser.source.len() {
        interfaces.push(parser.parse_type());
    }
    ClassGeneric {
        type_params,
        bounds,
        super_ty,
        interfaces,
    }
}

pub(crate) fn parse_method_signature(signature: &str) -> MethodGeneric {
    let mut parser = Parser::new(signature);
    let (type_params, bounds) = if parser.peek() == Some(b'<') {
        parser.parse_type_params()
    } else {
        (Vec::new(), BTreeMap::new())
    };
    let mut params = Vec::new();
    if parser.expect(b'(') {
        while let Some(byte) = parser.peek() {
            if byte == b')' {
                parser.pos += 1;
                break;
            }
            params.push(parser.parse_type());
        }
    }
    let ret = parser.parse_type();
    MethodGeneric {
        type_params,
        bounds,
        params,
        ret,
    }
}

pub(crate) fn parse_field_signature(signature: &str) -> GType {
    parse_type_signature(signature)
}
