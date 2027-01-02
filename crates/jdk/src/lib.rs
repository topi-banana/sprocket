//! Shared JDK class, field, method, and generic-signature metadata.
//!
//! The generated tables are `no_std`-compatible and are shared by the
//! compiler frontend and the IDE/linter semantic layer so that class
//! hierarchies, members, constants, and signatures agree everywhere.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod generic;
pub mod lookup;
pub mod table;

pub use generic::{class_signature, field_signature, method_signature};
pub use lookup::{
    class_exists, class_info, class_supertypes, fields_of, find_field, find_field_in_hierarchy,
    find_method_exact, is_interface, is_subtype_name, methods_named, methods_of,
    resolve_simple_class,
};
pub use table::{ClassInfo, FieldConstant, FieldSig, MethodSig};
