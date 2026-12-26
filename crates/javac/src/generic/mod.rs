//! JVM generic signature model and parser.

//! Generic signature types and JVM generic-signature parsing.

mod parser;
mod types;

pub(crate) use parser::{
    ClassGeneric, MethodGeneric, parse_class_signature, parse_field_signature,
    parse_method_signature, parse_type_signature,
};
pub(crate) use types::GType;
