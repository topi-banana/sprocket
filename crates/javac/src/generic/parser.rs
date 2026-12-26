use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::types::GType;
use crate::model::JType;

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
