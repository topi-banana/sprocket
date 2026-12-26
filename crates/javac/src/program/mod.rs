//! Whole-program analysis: hierarchy lookup, bridges, captures, and accessors.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::model::{
    ACC_BRIDGE, ACC_ENUM, ACC_FINAL, ACC_INTERFACE, ACC_PRIVATE, ACC_STATIC, ACC_SUPER,
    ACC_SYNTHETIC, AccessorInfo, AccessorKind, AnnotationDecl, AnnotationValue, AssignOp, Block,
    BridgeInfo, CaptureVar, ClassDecl, ConstValue, EnumSwitchMapInfo, Expr, FieldDecl, InitItem,
    JType, MethodDecl, Param, Stmt, UnaryOp, jtype_from_descriptor, jtypes_from_descriptor,
};

mod assignability;
mod binding_scope;
mod bridge_set;
mod bridges;
mod capture_assign;
mod captures;
mod class_constants;
mod collect_super_sites;
mod const_eval;
mod constants;
mod enum_helpers;
mod freevar_scan;
mod freevar_scan_stmt;
mod freevar_types;
mod hierarchy;
mod lookup;
mod outer_need;
mod outer_need_scan;
mod outer_scopes;
mod overload;
mod overload_rank;
mod site_ids;
mod state;
mod subtyping;
mod super_accessor_build;
mod super_accessor_resolve;
mod super_accessors;
mod super_sites;
mod types;

pub(crate) use assignability::*;
pub(crate) use binding_scope::*;
pub(crate) use bridge_set::*;
pub(crate) use bridges::*;
pub(crate) use capture_assign::*;
pub(crate) use captures::*;
pub(crate) use class_constants::*;
pub(crate) use collect_super_sites::*;
pub(crate) use const_eval::*;
pub(crate) use constants::*;
pub(crate) use freevar_scan::*;
pub(crate) use freevar_types::*;
pub(crate) use hierarchy::*;
pub(crate) use outer_need::*;
pub(crate) use outer_scopes::*;
pub(crate) use overload::*;
pub(crate) use overload_rank::*;
pub(crate) use site_ids::*;
pub(crate) use subtyping::*;
pub(crate) use super_accessor_build::*;
pub(crate) use super_accessor_resolve::*;
pub(crate) use super_sites::*;
pub(crate) use types::*;
