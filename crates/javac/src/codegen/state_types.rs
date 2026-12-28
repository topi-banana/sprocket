use super::*;

#[derive(Debug, Clone)]
pub(crate) struct LocalVarInfo {
    pub(crate) name: String,
    pub(crate) ty: JType,
    pub(crate) gty: GType,
    pub(crate) slot: u16,
    pub(crate) start: u32,
    pub(crate) end: Option<u32>,
    pub(crate) const_value: Option<ConstValue>,
    pub(crate) is_constant: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct LabelInfo {
    pub(crate) offset: Option<u32>,
    pub(crate) frame_stack: Option<Vec<VType>>,
    pub(crate) expected_stack: Option<Vec<VType>>,
    pub(crate) frame_defined: Option<Vec<bool>>,
    pub(crate) expected_defined: Option<Vec<bool>>,
    pub(crate) referenced: bool,
    pub(crate) frame_needed: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct CallGenericInfo {
    pub(crate) return_gtype: GType,
    pub(crate) param_gtypes: Vec<GType>,
    pub(crate) bounds: BTreeMap<String, GType>,
    pub(crate) return_erased: JType,
}

pub(crate) type ResolveCallCache =
    RefCell<BTreeMap<(usize, usize, usize), Option<(MethodInfo, CallKind)>>>;

#[derive(Debug, Clone)]
pub(crate) struct Fixup {
    pub(crate) position: usize,
    pub(crate) branch_pc: u32,
    pub(crate) label: usize,
    pub(crate) break_goto: bool,
    pub(crate) switch_break: bool,
    pub(crate) no_chain: bool,
    pub(crate) explicit_no_chain: bool,
    pub(crate) try_exit_goto: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SwitchFixup {
    pub(crate) position: usize,
    pub(crate) switch_pc: u32,
    pub(crate) label: usize,
}

pub(crate) struct LoopContext {
    pub(crate) break_label: usize,
    pub(crate) continue_label: Option<usize>,
    pub(crate) finalizer_depth: usize,
    pub(crate) scope_depth: usize,
    pub(crate) is_switch: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum FinalizerKind {
    Empty,
    Block(Block),
    TwrClose {
        ty: JType,
        slot: u16,
        needs_null_check: bool,
        line: u32,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct FinalizerFrame {
    pub(crate) kind: FinalizerKind,
    pub(crate) gaps: Vec<u32>,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingHandler {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) handler: usize,
    pub(crate) catch_index: u16,
}
