//! Shared Java semantic analysis over the source model.
//!
//! These queries operate on the extracted language model and JDK metadata.
//! They are consumed by the compiler driver during whole-program lowering and
//! by IDE-facing semantic analysis in `sprocket-semantic::ide`.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::model::{
    ACC_FINAL, ACC_PRIVATE, ACC_STATIC, ACC_SYNTHETIC, AnnotationDecl, AnnotationValue, Block,
    ClassDecl, ConstValue, Expr, InitItem, JType, MethodDecl, Param, Stmt, jtype_from_descriptor,
    jtypes_from_descriptor,
};

mod assignability;
mod class_constants;
mod const_eval;
mod constants;
mod expr_types;
mod hierarchy;
mod info;
mod overload;
mod overload_rank;
mod subtyping;

pub use assignability::*;
pub use class_constants::*;
pub use const_eval::*;
pub use constants::*;
pub use expr_types::*;
pub use hierarchy::*;
pub use info::*;
pub use overload::*;
pub use overload_rank::*;
pub use subtyping::*;
