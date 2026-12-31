//! Whole-program analysis: hierarchy lookup, bridges, captures, and accessors.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use sprocket_semantic::model::{
    ACC_BRIDGE, ACC_ENUM, ACC_FINAL, ACC_INTERFACE, ACC_PRIVATE, ACC_STATIC, ACC_SUPER,
    ACC_SYNTHETIC, AccessorInfo, AccessorKind, AssignOp, Block, BridgeInfo, CaptureVar, ClassDecl,
    EnumSwitchMapInfo, Expr, FieldDecl, InitItem, JType, MethodDecl, Param, Stmt, UnaryOp,
    jtype_from_descriptor, jtypes_from_descriptor,
};

mod binding_scope;
mod bridge_set;
mod bridges;
mod capture_assign;
mod captures;
mod collect_super_sites;
mod enum_helpers;
mod freevar_scan;
mod freevar_scan_stmt;
mod freevar_types;
mod lookup;
mod outer_need;
mod outer_need_scan;
mod outer_scopes;
mod site_ids;
mod state;
mod super_accessor_build;
mod super_accessor_resolve;
mod super_accessors;
mod super_sites;
mod types;

pub(crate) use sprocket_semantic::analysis::*;

pub(crate) use binding_scope::*;
pub(crate) use bridge_set::*;
pub(crate) use bridges::*;
pub(crate) use capture_assign::*;
pub(crate) use captures::*;
pub(crate) use collect_super_sites::*;
pub(crate) use freevar_scan::*;
pub(crate) use freevar_types::*;
pub(crate) use outer_need::*;
pub(crate) use outer_scopes::*;
pub(crate) use site_ids::*;
pub(crate) use super_accessor_build::*;
pub(crate) use super_accessor_resolve::*;
pub(crate) use super_sites::*;
pub(crate) use types::*;
