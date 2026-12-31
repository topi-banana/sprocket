//! JVM bytecode emission and stack-map construction for the class-file backend.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::pool::ConstantPool;
use crate::program::{FieldInfo, MethodInfo, Program, assignable_with_boxing, is_subtype};
use sprocket_semantic::generic::{
    ClassGeneric, GType, MethodGeneric, parse_class_signature, parse_field_signature,
    parse_method_signature, parse_type_signature,
};
use sprocket_semantic::model::{
    ACC_PRIVATE, ACC_STATIC, AccessorInfo, AccessorKind, AssignOp, BinOp, Block, ClassDecl,
    ConstValue, Expr, InitItem, JType, MethodDecl, Stmt, SwitchCaseDecl, UnaryOp,
    jtype_from_descriptor, jtypes_from_descriptor, resolve_type_name,
};

mod accessor_emit;
mod assignment;
mod assignment_array;
mod assignment_field;
mod assignment_name;
mod binary_expr;
mod block;
mod boxed_inc_dec;
mod boxing;
mod branches;
mod bridge_emit;
mod builtins;
mod call_generic;
mod call_kind;
mod calls;
mod capture_emit;
mod cast;
mod clinit;
mod compare_branch;
mod compound;
mod cond_false;
mod cond_true;
mod const_conv;
mod const_emit;
mod const_eval;
mod const_eval_binary;
mod const_eval_ops;
mod const_support;
mod constant_load;
mod constant_refs;
mod constructors;
mod convert_stack;
mod emitter;
mod expr_as;
mod expr_emit;
mod expr_emit_cast;
mod expr_emit_field;
mod expr_emit_name;
mod expr_emit_new;
mod expr_gtype;
mod expr_type;
mod external_fields;
mod external_methods;
mod field_assignment;
mod field_inc_dec;
mod field_lookup;
mod finish;
mod finish_remap;
mod finish_resolve;
mod format_num;
mod frames;
mod gtype_ops;
mod gtype_unify;
mod inc_dec;
mod invocation_args;
mod labels;
mod lines;
mod load_store;
mod locals;
mod method_emit;
mod names;
mod opcodes;
mod ref_scan;
mod resolve_call;
mod site_resolve;
mod state_types;
mod stmt_assert;
mod stmt_control;
mod stmt_emit;
mod stmt_enhanced_for;
mod stmt_local;
mod stmt_switch;
mod stmt_try;
mod string_concat;
mod string_switch;
mod supertypes;
mod switch_emit;
mod switch_maps;
mod twr;
/// Verification type used for stack maps and stack tracking.
mod types;
mod unary;

pub(crate) use boxing::*;
pub(crate) use builtins::*;
pub(crate) use call_kind::*;
pub(crate) use const_conv::*;
pub(crate) use constant_refs::*;
pub(crate) use external_fields::*;
pub(crate) use external_methods::*;
pub(crate) use format_num::*;
pub(crate) use lines::*;
pub(crate) use names::*;
pub(crate) use opcodes::*;
pub(crate) use state_types::*;
pub(crate) use switch_maps::*;
pub(crate) use types::*;

pub(crate) struct MethodGen<'a> {
    pub(crate) program: &'a Program,
    pub(crate) class: &'a ClassDecl,
    pub(crate) method: &'a MethodDecl,
    pub(crate) pool: &'a mut ConstantPool,
    pub(crate) bootstraps: &'a mut Vec<BootstrapMethod>,
    pub(crate) code: Vec<u8>,
    pub(crate) labels: Vec<LabelInfo>,
    pub(crate) fixups: Vec<Fixup>,
    pub(crate) switch_fixups: Vec<SwitchFixup>,
    pub(crate) lines: Vec<(u32, u32)>,
    pub(crate) pending_line: Option<u32>,
    pub(crate) last_line: Option<u32>,
    pub(crate) suppress_next_line: bool,
    pub(crate) locals: Vec<LocalVarInfo>,
    pub(crate) scopes: Vec<Vec<usize>>,
    pub(crate) stack: Vec<VType>,
    pub(crate) defined: Vec<bool>,
    pub(crate) stack_height: u16,
    pub(crate) max_stack: u16,
    pub(crate) max_locals: u16,
    pub(crate) reachable: bool,
    pub(crate) loops: Vec<LoopContext>,
    pub(crate) local_visibility_floor: usize,
    pub(crate) slot_floor: u16,
    pub(crate) pending_handlers: Vec<PendingHandler>,
    pub(crate) terminators: Vec<u32>,
    pub(crate) chain_fixed: bool,
    pub(crate) finalizers: Vec<FinalizerFrame>,
    pub(crate) this_initialized: bool,
    pub(crate) this_init_pc: Option<u32>,
    pub(crate) type_bounds: BTreeMap<String, GType>,
    pub(crate) expected_gtype: Option<GType>,
    pub(crate) raw_field_access: bool,
    pub(crate) in_instance_init: bool,
    pub(crate) call_generic_cache: RefCell<BTreeMap<(usize, usize, usize), CallGenericInfo>>,
    pub(crate) resolve_call_cache: ResolveCallCache,
}

impl<'a> MethodGen<'a> {
    pub(crate) fn compile(
        program: &'a Program,
        class: &'a ClassDecl,
        method: &'a MethodDecl,
        pool: &'a mut ConstantPool,
        bootstraps: &'a mut Vec<BootstrapMethod>,
    ) -> CompiledMethod {
        let mut generator = Self {
            program,
            class,
            method,
            pool,
            bootstraps,
            code: Vec::new(),
            labels: Vec::new(),
            fixups: Vec::new(),
            switch_fixups: Vec::new(),
            lines: Vec::new(),
            pending_line: None,
            last_line: None,
            suppress_next_line: false,
            locals: Vec::new(),
            scopes: Vec::new(),
            stack: Vec::new(),
            defined: Vec::new(),
            stack_height: 0,
            max_stack: 0,
            max_locals: 0,
            reachable: true,
            loops: Vec::new(),
            local_visibility_floor: 0,
            slot_floor: 0,
            pending_handlers: Vec::new(),
            terminators: Vec::new(),
            chain_fixed: false,
            finalizers: Vec::new(),
            this_initialized: !method.is_constructor,
            this_init_pc: None,
            type_bounds: BTreeMap::new(),
            expected_gtype: None,
            raw_field_access: false,
            in_instance_init: false,
            call_generic_cache: RefCell::new(BTreeMap::new()),
            resolve_call_cache: RefCell::new(BTreeMap::new()),
        };
        generator.emit_method();
        generator.finish()
    }
}
