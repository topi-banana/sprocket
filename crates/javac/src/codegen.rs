use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::model::{
    ACC_STATIC, AssignOp, BinOp, Block, ClassDecl, ConstValue, Expr, InitItem, JType, MethodDecl,
    Stmt, UnaryOp,
};
use crate::pool::ConstantPool;
use crate::program::{FieldInfo, MethodInfo, Program};

/// Verification type used for stack maps and stack tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VType {
    Top,
    Int,
    Float,
    Double,
    Long,
    Null,
    Object(String),
}

impl VType {
    pub(crate) fn from_jtype(ty: &JType) -> Self {
        match ty {
            JType::Void => Self::Top,
            JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => Self::Int,
            JType::Long => Self::Long,
            JType::Float => Self::Float,
            JType::Double => Self::Double,
            JType::Null => Self::Null,
            JType::Object(name) => Self::Object(name.clone()),
            JType::Array(_) => Self::Object(ty.descriptor()),
        }
    }

    pub(crate) const fn slots(&self) -> u16 {
        match self {
            Self::Long | Self::Double => 2,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StackMapFrame {
    pub offset: u16,
    pub locals: Vec<VType>,
    pub stack: Vec<VType>,
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledLocalVar {
    pub name: String,
    pub descriptor: String,
    pub start: u16,
    pub length: u16,
    pub slot: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct BootstrapMethod {
    pub recipe: String,
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledMethod {
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    pub line_table: Vec<(u16, u16)>,
    pub local_vars: Vec<CompiledLocalVar>,
    pub frames: Vec<StackMapFrame>,
    pub param_names: Vec<String>,
    pub initial_locals: Vec<VType>,
}

#[derive(Debug, Clone)]
struct LocalVarInfo {
    name: String,
    ty: JType,
    slot: u16,
    start: u32,
    end: Option<u32>,
}

#[derive(Debug, Clone)]
struct LabelInfo {
    offset: Option<u32>,
    frame_stack: Option<Vec<VType>>,
    expected_stack: Option<Vec<VType>>,
    referenced: bool,
}

#[derive(Debug, Clone)]
struct Fixup {
    position: usize,
    branch_pc: u32,
    label: usize,
}

struct LoopContext {
    break_label: usize,
    continue_label: usize,
}

pub(crate) struct MethodGen<'a> {
    program: &'a Program,
    class: &'a ClassDecl,
    method: &'a MethodDecl,
    pool: &'a mut ConstantPool,
    bootstraps: &'a mut Vec<BootstrapMethod>,
    code: Vec<u8>,
    labels: Vec<LabelInfo>,
    fixups: Vec<Fixup>,
    lines: Vec<(u32, u32)>,
    pending_line: Option<u32>,
    last_line: Option<u32>,
    locals: Vec<LocalVarInfo>,
    scopes: Vec<Vec<usize>>,
    stack: Vec<VType>,
    stack_height: u16,
    max_stack: u16,
    max_locals: u16,
    reachable: bool,
    loops: Vec<LoopContext>,
    local_visibility_floor: usize,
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
            lines: Vec::new(),
            pending_line: None,
            last_line: None,
            locals: Vec::new(),
            scopes: Vec::new(),
            stack: Vec::new(),
            stack_height: 0,
            max_stack: 0,
            max_locals: 0,
            reachable: true,
            loops: Vec::new(),
            local_visibility_floor: 0,
        };
        generator.emit_method();
        generator.finish()
    }

    // ------------------------------------------------------------------
    // Low-level emission
    // ------------------------------------------------------------------

    fn set_line(&mut self, line: u32) {
        self.pending_line = Some(line);
    }

    fn flush_line(&mut self) {
        if let Some(line) = self.pending_line.take()
            && self.last_line != Some(line)
        {
            self.lines.push((self.code.len() as u32, line));
            self.last_line = Some(line);
        }
    }

    fn emit_op(&mut self, opcode: u8) {
        self.flush_line();
        self.code.push(opcode);
    }

    fn emit_u1(&mut self, opcode: u8, arg: u8) {
        self.flush_line();
        self.code.push(opcode);
        self.code.push(arg);
    }

    fn emit_u2(&mut self, opcode: u8, arg: u16) {
        self.flush_line();
        self.code.push(opcode);
        self.code.extend_from_slice(&arg.to_be_bytes());
    }

    fn emit_ldc(&mut self, index: u16) {
        if index <= u8::MAX as u16 {
            self.emit_u1(0x12, index as u8);
        } else {
            self.emit_u2(0x13, index);
        }
    }

    fn push_stack(&mut self, ty: VType) {
        self.stack_height += ty.slots();
        if self.stack_height > self.max_stack {
            self.max_stack = self.stack_height;
        }
        self.stack.push(ty);
    }

    fn pop_stack(&mut self) -> VType {
        let ty = self.stack.pop().unwrap_or(VType::Top);
        self.stack_height = self.stack_height.saturating_sub(ty.slots());
        ty
    }

    fn sync_stack_height(&mut self) {
        self.stack_height = self.stack.iter().map(VType::slots).sum();
        if self.stack_height > self.max_stack {
            self.max_stack = self.stack_height;
        }
    }

    fn new_label(&mut self) -> usize {
        let id = self.labels.len();
        self.labels.push(LabelInfo {
            offset: None,
            frame_stack: None,
            expected_stack: None,
            referenced: false,
        });
        id
    }

    fn reference_label(&mut self, label: usize, stack: Vec<VType>) {
        let info = &mut self.labels[label];
        info.referenced = true;
        if info.offset.is_some() {
            if info.frame_stack.is_none() {
                info.frame_stack = Some(stack);
            }
        } else if info.expected_stack.is_none() {
            info.expected_stack = Some(stack);
        }
    }

    fn place_label(&mut self, label: usize) {
        let pc = self.code.len() as u32;
        let expected = self.labels[label].expected_stack.clone();
        let stack = expected.unwrap_or_else(|| self.stack.clone());
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.frame_stack = Some(stack.clone());
        self.stack = stack;
        self.reachable = true;
        self.sync_stack_height();
    }

    fn emit_branch(&mut self, opcode: u8, label: usize) {
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(opcode);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
        });
    }

    fn emit_goto(&mut self, label: usize) {
        self.emit_branch(0xa7, label);
        self.reachable = false;
    }

    // ------------------------------------------------------------------
    // Line number and local variable helpers
    // ------------------------------------------------------------------

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            let pc = self.code.len() as u32;
            for index in scope {
                if let Some(local) = self.locals.get_mut(index) {
                    local.end = Some(pc);
                }
            }
        }
    }

    fn allocate_slot(&mut self, size: u16) -> u16 {
        let mut slot = 0u16;
        loop {
            let mut conflict = false;
            for local in &self.locals {
                if local.end.is_some() {
                    continue;
                }
                let local_size = local.ty.slots();
                let local_end = local.slot + local_size;
                let candidate_end = slot + size;
                if slot < local_end && local.slot < candidate_end {
                    conflict = true;
                    slot = local_end;
                    break;
                }
            }
            if !conflict {
                if slot + size > self.max_locals {
                    self.max_locals = slot + size;
                }
                return slot;
            }
        }
    }

    fn declare_local(&mut self, name: &str, ty: JType, slot: u16, start: u32) {
        let index = self.locals.len();
        self.locals.push(LocalVarInfo {
            name: name.to_string(),
            ty,
            slot,
            start,
            end: None,
        });
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(index);
        }
        if slot + self.locals[index].ty.slots() > self.max_locals {
            self.max_locals = slot + self.locals[index].ty.slots();
        }
    }

    fn active_local(&self, name: &str) -> Option<(u16, JType)> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .map(|(_, local)| (local.slot, local.ty.clone()))
    }

    fn end_all_locals(&mut self) {
        let pc = self.code.len() as u32;
        for local in &mut self.locals {
            if local.end.is_none() {
                local.end = Some(pc);
            }
        }
        self.scopes.clear();
    }

    // ------------------------------------------------------------------
    // Method setup and finish
    // ------------------------------------------------------------------

    fn emit_method(&mut self) {
        self.push_scope();
        let is_static = self.method.flags & ACC_STATIC != 0;
        let mut next_slot = 0u16;
        if !is_static {
            let this_ty = JType::Object(self.class.internal_name.clone());
            self.declare_local("this", this_ty, next_slot, 0);
            next_slot += 1;
        }
        for param in &self.method.params {
            let size = param.ty.slots();
            self.declare_local(&param.name, param.ty.clone(), next_slot, 0);
            next_slot += size;
        }
        self.max_locals = next_slot;
        if self.method.is_constructor {
            self.emit_constructor();
        } else if self.method.name == "<clinit>" {
            self.emit_clinit();
        } else if let Some(body) = &self.method.body {
            self.emit_block_contents(body);
            if self.reachable && self.method.return_ty == JType::Void {
                self.set_line(self.method.closing_line);
                self.emit_op(0xb1);
                self.reachable = false;
            }
        } else if self.method.return_ty == JType::Void {
            // Abstract/no-body methods should not be compiled.
        }
        self.end_all_locals();
    }

    fn emit_constructor(&mut self) {
        let body = self.method.body.clone().unwrap_or(Block {
            statements: Vec::new(),
            closing_line: self.method.line,
        });
        let mut statements = body.statements.clone();
        let mut explicit_call_emitted = false;
        let mut skip_first_statement = false;
        if let Some(first) = statements.first()
            && let Some((is_this, args)) = constructor_call(first)
        {
            // Emit explicit super(...) / this(...) at the call line.
            self.set_line(first_line(first));
            self.emit_op(0x2a); // aload_0
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            let target_owner = if is_this {
                self.class.internal_name.clone()
            } else {
                self.class.super_name.clone()
            };
            let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
            let method_info = self.program.resolve_constructor(&target_owner, &arg_types);
            let descriptor = method_info.as_ref().map_or_else(
                || make_ctor_descriptor(&arg_types),
                |info| info.descriptor.clone(),
            );
            self.emit_arguments(args, method_info.as_ref().map(|m| m.params.as_slice()));
            let methodref = self.pool.methodref(&target_owner, "<init>", &descriptor);
            for _ in 0..=args.len() {
                self.pop_stack();
            }
            self.emit_u2(0xb7, methodref);
            explicit_call_emitted = true;
            skip_first_statement = true;
            if is_this {
                // this(...) replaces field initialization.
                self.emit_constructor_body(&statements[1..], body.closing_line);
                return;
            }
        }
        if !explicit_call_emitted {
            self.set_line(self.method.line);
            self.emit_op(0x2a); // aload_0
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.emit_arguments(&[], None);
            let methodref = self.pool.methodref(&self.class.super_name, "<init>", "()V");
            self.pop_stack();
            self.emit_u2(0xb7, methodref);
        }
        // Instance field initializers and initializer blocks are not in the
        // constructor parameter scope.
        let previous_floor = self.local_visibility_floor;
        self.local_visibility_floor = self.locals.len();
        for item in &self.class.instance_init {
            self.emit_init_item(item, false);
        }
        self.local_visibility_floor = previous_floor;
        if skip_first_statement {
            statements.remove(0);
        }
        self.emit_constructor_body(&statements, body.closing_line);
    }

    fn emit_constructor_body(&mut self, statements: &[Stmt], closing_line: u32) {
        self.emit_statements_no_scope(statements);
        if self.reachable {
            if !self.method.synthetic_default {
                self.set_line(closing_line);
            }
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }

    fn emit_clinit(&mut self) {
        for item in &self.class.static_init {
            self.emit_init_item(item, true);
        }
        if self.reachable {
            let end_line =
                self.class
                    .static_init
                    .last()
                    .map_or(self.class.line, |item| match item {
                        InitItem::Field { line, .. } => *line,
                        InitItem::Block(block) => block.closing_line,
                    });
            self.set_line(end_line);
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }

    fn emit_init_item(&mut self, item: &InitItem, is_static: bool) {
        match item {
            InitItem::Field {
                name,
                ty,
                expr,
                line,
            } => {
                self.set_line(*line);
                if !is_static {
                    self.emit_op(0x2a);
                    self.push_stack(VType::Object(self.class.internal_name.clone()));
                }
                self.emit_expr_as(expr, ty);
                let fieldref =
                    self.pool
                        .fieldref(&self.class.internal_name, name, &ty.descriptor());
                if is_static {
                    self.pop_stack();
                    self.emit_u2(0xb3, fieldref);
                } else {
                    self.pop_stack(); // value
                    self.pop_stack(); // receiver
                    self.emit_u2(0xb5, fieldref);
                }
            }
            InitItem::Block(block) => {
                self.emit_block(block);
            }
        }
    }

    fn finish(mut self) -> CompiledMethod {
        let code_len = self.code.len() as u32;
        if self.locals.iter().any(|local| local.end.is_none()) {
            self.end_all_locals();
        }
        for fixup in &self.fixups {
            let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
            let offset = (target - fixup.branch_pc as i32) as i16;
            let bytes = offset.to_be_bytes();
            self.code[fixup.position] = bytes[0];
            self.code[fixup.position + 1] = bytes[1];
        }
        // Build stack map frames from referenced labels.
        let mut frame_labels: Vec<(u32, Vec<VType>, Vec<VType>)> = Vec::new();
        for label in &self.labels {
            if !label.referenced {
                continue;
            }
            let Some(offset) = label.offset else {
                continue;
            };
            let stack = label.frame_stack.clone().unwrap_or_default();
            let locals = self.frame_locals_at(offset);
            frame_labels.push((offset, locals, stack));
        }
        frame_labels.sort_by_key(|(offset, _, _)| *offset);
        frame_labels.dedup_by_key(|(offset, _, _)| *offset);
        let frames = frame_labels
            .into_iter()
            .map(|(offset, locals, stack)| StackMapFrame {
                offset: offset as u16,
                locals,
                stack,
            })
            .collect();
        let mut local_vars: Vec<CompiledLocalVar> = self
            .locals
            .iter()
            .map(|local| {
                let end = local.end.unwrap_or(code_len);
                CompiledLocalVar {
                    name: local.name.clone(),
                    descriptor: local.ty.descriptor(),
                    start: local.start as u16,
                    length: end.saturating_sub(local.start) as u16,
                    slot: local.slot,
                }
            })
            .collect();
        local_vars.sort_by(|left, right| {
            (left.start + left.length)
                .cmp(&(right.start + right.length))
                .then_with(|| left.slot.cmp(&right.slot))
                .then_with(|| left.start.cmp(&right.start))
        });
        let line_table = self
            .lines
            .into_iter()
            .map(|(pc, line)| (pc as u16, line.min(u32::from(u16::MAX)) as u16))
            .collect();
        let mut initial_locals = Vec::new();
        if self.method.flags & ACC_STATIC == 0 {
            initial_locals.push(VType::Object(self.class.internal_name.clone()));
        }
        for param in &self.method.params {
            initial_locals.push(VType::from_jtype(&param.ty));
        }
        CompiledMethod {
            name: self.method.name.clone(),
            descriptor: self.method.descriptor.clone(),
            flags: self.method.flags,
            max_stack: self.max_stack,
            max_locals: self.max_locals,
            code: self.code,
            line_table,
            local_vars,
            frames,
            param_names: self
                .method
                .params
                .iter()
                .map(|param| param.name.clone())
                .collect(),
            initial_locals,
        }
    }

    fn frame_locals_at(&self, pc: u32) -> Vec<VType> {
        let mut entries: Vec<&LocalVarInfo> = self
            .locals
            .iter()
            .filter(|local| {
                let end = local.end.unwrap_or(u32::MAX);
                local.start <= pc && pc < end
            })
            .collect();
        entries.sort_by_key(|local| local.slot);
        let mut result = Vec::new();
        let mut expected_slot = 0u16;
        let mut last_slot_taken = 0u16;
        for local in entries {
            let size = local.ty.slots();
            if local.slot < last_slot_taken {
                continue;
            }
            while expected_slot < local.slot {
                result.push(VType::Top);
                expected_slot += 1;
            }
            result.push(VType::from_jtype(&local.ty));
            expected_slot = local.slot + size;
            last_slot_taken = expected_slot;
            if size == 2 {
                // wide types occupy one verification entry
            }
        }
        result
    }

    // ------------------------------------------------------------------
    // Type resolution
    // ------------------------------------------------------------------

    fn class_internal_for_name(&self, name: &str) -> Option<String> {
        if let Some(class) = self.program.class_by_name(name) {
            return Some(class.internal_name.clone());
        }
        Some(
            match name {
                "System" => "java/lang/System",
                "String" => "java/lang/String",
                "Math" => "java/lang/Math",
                "Object" => "java/lang/Object",
                "Integer" => "java/lang/Integer",
                "Long" => "java/lang/Long",
                "Double" => "java/lang/Double",
                "Float" => "java/lang/Float",
                "Boolean" => "java/lang/Boolean",
                "Character" => "java/lang/Character",
                "StringBuilder" => "java/lang/StringBuilder",
                "StringBuffer" => "java/lang/StringBuffer",
                _ => return None,
            }
            .to_string(),
        )
    }

    fn receiver_class_name(&self, expr: &Expr) -> Option<String> {
        if let Expr::Name(name, _) = expr {
            if self.active_local(name).is_some() {
                return None;
            }
            if self.lookup_field_in_current(name).is_some() {
                return None;
            }
            return self.class_internal_for_name(name);
        }
        None
    }

    fn lookup_field_in_current(&self, name: &str) -> Option<FieldInfo> {
        self.program.resolve_field(&self.class.internal_name, name)
    }

    fn resolve_field_expr(&self, receiver: &Expr, name: &str) -> Option<FieldInfo> {
        if let Some(class) = self.receiver_class_name(receiver) {
            if class == "java/lang/System" {
                let ty = match name {
                    "out" | "err" => JType::Object("java/io/PrintStream".into()),
                    "in" => JType::Object("java/io/InputStream".into()),
                    _ => return None,
                };
                return Some(FieldInfo {
                    owner: class,
                    name: name.to_string(),
                    ty,
                    flags: ACC_STATIC,
                    constant: None,
                });
            }
            if let Some(field) = self.program.resolve_field(&class, name) {
                return Some(field);
            }
            return None;
        }
        let receiver_ty = self.expr_type(receiver);
        match receiver_ty {
            JType::Object(class) => self.program.resolve_field(&class, name),
            _ => None,
        }
    }

    fn field_site_owner(&self, receiver: &Expr, field: &FieldInfo) -> String {
        if let Some(class) = self.receiver_class_name(receiver) {
            return class;
        }
        match self.expr_type(receiver) {
            JType::Object(class) => class,
            _ => field.owner.clone(),
        }
    }

    fn call_site_owner(&self, callee: &Expr, info: &MethodInfo) -> String {
        match callee {
            Expr::Name(..) => self.class.internal_name.clone(),
            Expr::Field { receiver, .. } => {
                if let Some(class) = self.receiver_class_name(receiver) {
                    class
                } else {
                    match self.expr_type(receiver) {
                        JType::Object(class) => class,
                        _ => info.owner.clone(),
                    }
                }
            }
            Expr::This(_) => self.class.internal_name.clone(),
            Expr::Super(_) => self.class.super_name.clone(),
            _ => info.owner.clone(),
        }
    }

    fn expr_type(&self, expr: &Expr) -> JType {
        match expr {
            Expr::IntLit(..) => JType::Int,
            Expr::LongLit(..) => JType::Long,
            Expr::FloatLit(..) => JType::Float,
            Expr::DoubleLit(..) => JType::Double,
            Expr::CharLit(..) => JType::Char,
            Expr::BoolLit(..) => JType::Boolean,
            Expr::StringLit(..) => JType::Object("java/lang/String".into()),
            Expr::NullLit(_) => JType::Null,
            Expr::This(_) => JType::Object(self.class.internal_name.clone()),
            Expr::Super(_) => JType::Object(self.class.super_name.clone()),
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return field.ty;
                }
                if let Some(class) = self.class_internal_for_name(name) {
                    return JType::Object(class);
                }
                JType::Object("java/lang/Object".into())
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    return JType::Int;
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return field.ty;
                }
                JType::Object("java/lang/Object".into())
            }
            Expr::New { type_name, .. } => JType::Object(type_name.clone()),
            Expr::NewArray {
                element,
                dims,
                init,
                ..
            } => {
                let count = if dims.is_empty() {
                    usize::from(init.is_some())
                } else {
                    dims.len()
                };
                let mut ty = element.clone();
                for _ in 0..count {
                    ty = JType::Array(Box::new(ty));
                }
                ty
            }
            Expr::ArrayAccess { array, .. } => match self.expr_type(array) {
                JType::Array(element) => *element,
                _ => JType::Object("java/lang/Object".into()),
            },
            Expr::ArrayInit { .. } => {
                JType::Array(Box::new(JType::Object("java/lang/Object".into())))
            }
            Expr::Instanceof { .. } => JType::Boolean,
            Expr::Unary { op, expr, .. } => {
                let inner = self.expr_type(expr);
                match op {
                    UnaryOp::Not => JType::Boolean,
                    UnaryOp::Plus | UnaryOp::Minus | UnaryOp::BitNot => {
                        if inner.is_int_like() {
                            JType::Int
                        } else {
                            inner
                        }
                    }
                    UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                        inner
                    }
                }
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.expr_type(lhs);
                let right = self.expr_type(rhs);
                match op {
                    BinOp::Eq
                    | BinOp::Ne
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
                    | BinOp::AndAnd
                    | BinOp::OrOr => JType::Boolean,
                    BinOp::Add => {
                        if is_string(&left) || is_string(&right) {
                            JType::Object("java/lang/String".into())
                        } else {
                            numeric_promote(&left, &right)
                        }
                    }
                    BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        numeric_promote(&left, &right)
                    }
                    BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
                        if left == JType::Long {
                            JType::Long
                        } else {
                            JType::Int
                        }
                    }
                    BinOp::And | BinOp::Or | BinOp::Xor => {
                        if left == JType::Boolean && right == JType::Boolean {
                            JType::Boolean
                        } else {
                            numeric_promote(&left, &right)
                        }
                    }
                }
            }
            Expr::Assign { lhs, .. } => self.lvalue_type(lhs),
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => {
                let then_ty = self.expr_type(then_expr);
                let else_ty = self.expr_type(else_expr);
                if then_ty == else_ty {
                    return then_ty;
                }
                if then_ty == JType::Null {
                    return else_ty;
                }
                if else_ty == JType::Null {
                    return then_ty;
                }
                if is_string(&then_ty) || is_string(&else_ty) {
                    return JType::Object("java/lang/String".into());
                }
                numeric_promote(&then_ty, &else_ty)
            }
            Expr::Cast { ty, .. } => ty.clone(),
            Expr::Call { callee, args, .. } => {
                if let Expr::Super(_) | Expr::This(_) = callee.as_ref() {
                    return JType::Void;
                }
                if let Some((info, _)) = self.resolve_call(callee, args) {
                    info.return_ty
                } else {
                    JType::Object("java/lang/Object".into())
                }
            }
        }
    }

    fn lvalue_type(&self, lhs: &Expr) -> JType {
        match lhs {
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return field.ty;
                }
                JType::Int
            }
            Expr::Field { receiver, name, .. } => self
                .resolve_field_expr(receiver, name)
                .map_or(JType::Int, |field| field.ty),
            _ => self.expr_type(lhs),
        }
    }

    fn resolve_call(&self, callee: &Expr, args: &[Expr]) -> Option<(MethodInfo, CallKind)> {
        let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
        match callee {
            Expr::Name(name, _) => {
                if let Some(info) =
                    self.program
                        .resolve_method(&self.class.internal_name, name, &arg_types)
                {
                    let kind = if info.flags & ACC_STATIC != 0 {
                        CallKind::Static
                    } else {
                        CallKind::Virtual
                    };
                    return Some((info, kind));
                }
                None
            }
            Expr::Field { receiver, name, .. } => {
                if let Some(class) = self.receiver_class_name(receiver) {
                    if class == "java/lang/Math" {
                        return builtin_math(name, &arg_types).map(|info| (info, CallKind::Static));
                    }
                    if let Some(info) = self.program.resolve_method(&class, name, &arg_types) {
                        let kind = if info.flags & ACC_STATIC != 0 {
                            CallKind::Static
                        } else {
                            CallKind::Virtual
                        };
                        return Some((info, kind));
                    }
                    return None;
                }
                if matches!(receiver.as_ref(), Expr::Super(_)) {
                    if let Some(info) =
                        self.program
                            .resolve_method(&self.class.super_name, name, &arg_types)
                    {
                        return Some((info, CallKind::Special));
                    }
                    return None;
                }
                let receiver_ty = self.expr_type(receiver);
                match receiver_ty {
                    JType::Object(class) => {
                        if class == "java/lang/String" || class == "String" {
                            return builtin_string_method(name, &arg_types)
                                .map(|info| (info, CallKind::Virtual));
                        }
                        if class == "java/io/PrintStream" {
                            return builtin_print_stream(name, &arg_types)
                                .map(|info| (info, CallKind::Virtual));
                        }
                        if class == "java/lang/Object" {
                            if name == "toString" && arg_types.is_empty() {
                                return Some((
                                    builtin_object_method("toString", "()Ljava/lang/String;"),
                                    CallKind::Virtual,
                                ));
                            }
                            if name == "equals" && arg_types.len() == 1 {
                                return Some((
                                    builtin_object_method("equals", "(Ljava/lang/Object;)Z"),
                                    CallKind::Virtual,
                                ));
                            }
                        }
                        if let Some(info) = self.program.resolve_method(&class, name, &arg_types) {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else if info.flags & 0x0002 != 0 {
                                CallKind::Special
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        None
                    }
                    _ => None,
                }
            }
            Expr::Super(_) => None,
            _ => None,
        }
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn eval_const_int(&self, expr: &Expr) -> Option<i64> {
        match expr {
            Expr::IntLit(value, _) => Some(i64::from(*value)),
            Expr::LongLit(value, _) => Some(*value),
            Expr::CharLit(value, _) => Some(i64::from(*value)),
            Expr::BoolLit(value, _) => Some(i64::from(*value)),
            Expr::Name(name, _) => {
                let field = self.lookup_field_in_current(name)?;
                if field.flags & (ACC_STATIC | 0x0010) != (ACC_STATIC | 0x0010) {
                    return None;
                }
                match field.constant? {
                    ConstValue::Integer(value) => Some(i64::from(value)),
                    ConstValue::Long(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Field { receiver, name, .. } => {
                let field = self.resolve_field_expr(receiver, name)?;
                if field.flags & (ACC_STATIC | 0x0010) != (ACC_STATIC | 0x0010) {
                    return None;
                }
                match field.constant? {
                    ConstValue::Integer(value) => Some(i64::from(value)),
                    ConstValue::Long(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Unary { op, expr, .. } => {
                let value = self.eval_const_int(expr)?;
                Some(match op {
                    UnaryOp::Plus => value,
                    UnaryOp::Minus => value.wrapping_neg(),
                    UnaryOp::BitNot => !value,
                    UnaryOp::Not => i64::from(value == 0),
                    _ => return None,
                })
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.eval_const_int(lhs)?;
                let right = self.eval_const_int(rhs)?;
                let value = match op {
                    BinOp::Add => left.wrapping_add(right),
                    BinOp::Sub => left.wrapping_sub(right),
                    BinOp::Mul => left.wrapping_mul(right),
                    BinOp::Div => left.checked_div(right)?,
                    BinOp::Rem => left.checked_rem(right)?,
                    BinOp::Shl => left.wrapping_shl(right as u32),
                    BinOp::Shr => left.wrapping_shr(right as u32),
                    BinOp::Ushr => ((left as u64).wrapping_shr(right as u32)) as i64,
                    BinOp::And => left & right,
                    BinOp::Or => left | right,
                    BinOp::Xor => left ^ right,
                    BinOp::Eq => i64::from(left == right),
                    BinOp::Ne => i64::from(left != right),
                    BinOp::Lt => i64::from(left < right),
                    BinOp::Le => i64::from(left <= right),
                    BinOp::Gt => i64::from(left > right),
                    BinOp::Ge => i64::from(left >= right),
                    BinOp::AndAnd => i64::from(left != 0 && right != 0),
                    BinOp::OrOr => i64::from(left != 0 || right != 0),
                };
                let ty = self.expr_type(expr);
                if ty.is_int_like() {
                    Some(i64::from(value as i32))
                } else {
                    Some(value)
                }
            }
            Expr::Cast { ty, expr, .. } => {
                let value = self.eval_const_int(expr)?;
                match ty {
                    JType::Byte => Some(i64::from(value as i8)),
                    JType::Short => Some(i64::from(value as i16)),
                    JType::Char => Some(i64::from(value as u16)),
                    JType::Int => Some(i64::from(value as i32)),
                    JType::Long => Some(value),
                    _ => None,
                }
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.eval_const_int(cond)? != 0 {
                    self.eval_const_int(then_expr)
                } else {
                    self.eval_const_int(else_expr)
                }
            }
            _ => None,
        }
    }

    fn eval_const_float(&self, expr: &Expr) -> Option<f64> {
        match expr {
            Expr::DoubleLit(bits, _) => Some(f64::from_bits(*bits)),
            Expr::FloatLit(bits, _) => Some(f64::from(f32::from_bits(*bits))),
            Expr::IntLit(value, _) => Some(f64::from(*value)),
            Expr::LongLit(value, _) => Some(*value as f64),
            Expr::CharLit(value, _) => Some(f64::from(*value)),
            Expr::Name(name, _) => {
                let field = self.lookup_field_in_current(name)?;
                match field.constant? {
                    ConstValue::Float(bits) => Some(f64::from(f32::from_bits(bits))),
                    ConstValue::Double(bits) => Some(f64::from_bits(bits)),
                    ConstValue::Integer(value) => Some(f64::from(value)),
                    ConstValue::Long(value) => Some(value as f64),
                    _ => None,
                }
            }
            Expr::Field { receiver, name, .. } => {
                let field = self.resolve_field_expr(receiver, name)?;
                match field.constant? {
                    ConstValue::Float(bits) => Some(f64::from(f32::from_bits(bits))),
                    ConstValue::Double(bits) => Some(f64::from_bits(bits)),
                    ConstValue::Integer(value) => Some(f64::from(value)),
                    ConstValue::Long(value) => Some(value as f64),
                    _ => None,
                }
            }
            Expr::Unary {
                op: UnaryOp::Minus,
                expr,
                ..
            } => Some(-self.eval_const_float(expr)?),
            Expr::Unary {
                op: UnaryOp::Plus,
                expr,
                ..
            } => self.eval_const_float(expr),
            Expr::Binary { op, lhs, rhs, .. } => {
                let left = self.eval_const_float(lhs)?;
                let right = self.eval_const_float(rhs)?;
                Some(match op {
                    BinOp::Add => left + right,
                    BinOp::Sub => left - right,
                    BinOp::Mul => left * right,
                    BinOp::Div => left / right,
                    BinOp::Rem => left % right,
                    _ => return None,
                })
            }
            Expr::Cast { ty, expr, .. } => match ty {
                JType::Float => Some(f64::from(self.eval_const_float(expr)? as f32)),
                JType::Double => self.eval_const_float(expr),
                JType::Int => Some(f64::from(self.eval_const_int(expr)? as i32)),
                JType::Long => Some(self.eval_const_int(expr)? as f64),
                _ => None,
            },
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.eval_const_int(cond)? != 0 {
                    self.eval_const_float(then_expr)
                } else {
                    self.eval_const_float(else_expr)
                }
            }
            _ => None,
        }
    }

    fn eval_const_string(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::StringLit(value, _) => Some(value.clone()),
            Expr::Name(name, _) => {
                let field = self.lookup_field_in_current(name)?;
                match field.constant? {
                    ConstValue::String(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Field { receiver, name, .. } => {
                let field = self.resolve_field_expr(receiver, name)?;
                match field.constant? {
                    ConstValue::String(value) => Some(value),
                    _ => None,
                }
            }
            Expr::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
                ..
            } if is_string(&self.expr_type(expr)) => {
                let mut left = self.eval_const_string(lhs)?;
                let right = self.eval_const_string(rhs)?;
                left.push_str(&right);
                Some(left)
            }
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                if self.eval_const_int(cond)? != 0 {
                    self.eval_const_string(then_expr)
                } else {
                    self.eval_const_string(else_expr)
                }
            }
            _ => None,
        }
    }

    fn const_eval(&self, expr: &Expr) -> Option<ConstValue> {
        let ty = self.expr_type(expr);
        match ty {
            JType::Boolean | JType::Byte | JType::Short | JType::Char | JType::Int => self
                .eval_const_int(expr)
                .map(|value| ConstValue::Integer(value as i32)),
            JType::Long => self.eval_const_int(expr).map(ConstValue::Long),
            JType::Float => self
                .eval_const_float(expr)
                .map(|value| ConstValue::Float((value as f32).to_bits())),
            JType::Double => self
                .eval_const_float(expr)
                .map(|value| ConstValue::Double(value.to_bits())),
            JType::Object(name) if name == "java/lang/String" => {
                self.eval_const_string(expr).map(ConstValue::String)
            }
            _ => None,
        }
    }

    fn emit_const_value(&mut self, value: &ConstValue) {
        match value {
            ConstValue::Integer(value) => self.emit_int(*value),
            ConstValue::Long(value) => self.emit_long(*value),
            ConstValue::Float(bits) => self.emit_float(*bits),
            ConstValue::Double(bits) => self.emit_double(*bits),
            ConstValue::String(value) => {
                let index = self.pool.string(value);
                self.emit_ldc(index);
                self.push_stack(VType::Object("java/lang/String".into()));
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> JType {
        if let Some(value) = self.const_eval(expr) {
            let ty = self.expr_type(expr);
            self.emit_const_value(&value);
            return ty;
        }
        match expr {
            Expr::IntLit(value, _) => {
                self.emit_int(*value);
                JType::Int
            }
            Expr::LongLit(value, _) => {
                self.emit_long(*value);
                JType::Long
            }
            Expr::FloatLit(bits, _) => {
                self.emit_float(*bits);
                JType::Float
            }
            Expr::DoubleLit(bits, _) => {
                self.emit_double(*bits);
                JType::Double
            }
            Expr::CharLit(value, _) => {
                self.emit_int(i32::from(*value));
                JType::Char
            }
            Expr::BoolLit(value, _) => {
                self.emit_op(if *value { 0x04 } else { 0x03 });
                self.push_stack(VType::Int);
                JType::Boolean
            }
            Expr::StringLit(value, _) => {
                let index = self.pool.string(value);
                self.emit_ldc(index);
                self.push_stack(VType::Object("java/lang/String".into()));
                JType::Object("java/lang/String".into())
            }
            Expr::NullLit(_) => {
                self.emit_op(0x01);
                self.push_stack(VType::Null);
                JType::Null
            }
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    self.emit_load(&ty, slot);
                    ty
                } else if let Some(field) = self.lookup_field_in_current(name) {
                    let owner = self.class.internal_name.clone();
                    if field.flags & ACC_STATIC != 0 {
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        self.emit_u2(0xb2, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    } else {
                        self.emit_op(0x2a);
                        self.push_stack(VType::Object(self.class.internal_name.clone()));
                        let index = self
                            .pool
                            .fieldref(&owner, &field.name, &field.ty.descriptor());
                        self.pop_stack();
                        self.emit_u2(0xb4, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    }
                    field.ty
                } else {
                    // Class reference expression; not a value.
                    JType::Object(
                        self.class_internal_for_name(name)
                            .unwrap_or_else(|| "java/lang/Object".into()),
                    )
                }
            }
            Expr::This(_) => {
                self.emit_op(0x2a);
                self.push_stack(VType::Object(self.class.internal_name.clone()));
                JType::Object(self.class.internal_name.clone())
            }
            Expr::Super(_) => {
                self.emit_op(0x2a);
                self.push_stack(VType::Object(self.class.internal_name.clone()));
                JType::Object(self.class.super_name.clone())
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    self.emit_expr(receiver);
                    self.pop_stack();
                    self.emit_op(0xbe);
                    self.push_stack(VType::Int);
                    return JType::Int;
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let descriptor = field.ty.descriptor();
                    let owner = self.field_site_owner(receiver, &field);
                    if field.flags & ACC_STATIC != 0 {
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.emit_u2(0xb2, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    } else {
                        self.emit_expr(receiver);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.pop_stack();
                        self.emit_u2(0xb4, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                    }
                    field.ty
                } else {
                    // Unsupported/unknown field access.
                    self.emit_expr(receiver);
                    JType::Object("java/lang/Object".into())
                }
            }
            Expr::Call { callee, args, .. } => self.emit_call(callee, args),
            Expr::New {
                type_name, args, ..
            } => {
                let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
                let class_index = self.pool.class(type_name);
                self.emit_u2(0xbb, class_index);
                self.push_stack(VType::Object(type_name.clone()));
                self.emit_op(0x59);
                self.push_stack(VType::Object(type_name.clone()));
                let ctor = self.program.resolve_constructor(type_name, &arg_types);
                let descriptor = ctor.as_ref().map_or_else(
                    || make_ctor_descriptor(&arg_types),
                    |info| info.descriptor.clone(),
                );
                self.emit_arguments(args, ctor.as_ref().map(|m| m.params.as_slice()));
                let methodref = self.pool.methodref(type_name, "<init>", &descriptor);
                for _ in 0..=args.len() {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Object(type_name.clone());
                }
                JType::Object(type_name.clone())
            }
            Expr::NewArray {
                element,
                dims,
                init,
                ..
            } => {
                let count = if dims.is_empty() {
                    usize::from(init.is_some())
                } else {
                    dims.len()
                };
                let mut array_ty = element.clone();
                for _ in 0..count {
                    array_ty = JType::Array(Box::new(array_ty));
                }
                if let Some(elements) = init {
                    self.emit_int(elements.len() as i32);
                    self.emit_new_array(element);
                    self.emit_array_init_body(element, elements);
                } else if dims.len() == 1 {
                    if let Some(Some(size)) = dims.first() {
                        self.emit_expr_as(size, &JType::Int);
                        self.emit_new_array(element);
                    } else {
                        self.emit_int(0);
                        self.emit_new_array(element);
                    }
                } else if !dims.is_empty() {
                    let all_sized = dims.iter().all(Option::is_some);
                    if all_sized {
                        for size in dims.iter().flatten() {
                            self.emit_expr_as(size, &JType::Int);
                        }
                        let class_index = self.pool.class(&array_ty.descriptor());
                        self.emit_u2(0xc5, class_index);
                        self.code.push(dims.len() as u8);
                        for _ in dims {
                            self.pop_stack();
                        }
                        self.push_stack(VType::from_jtype(&array_ty));
                    } else {
                        self.emit_int(0);
                        self.emit_new_array(element);
                    }
                }
                array_ty
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element_ty = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                self.emit_expr(array);
                self.emit_expr_as(index, &JType::Int);
                self.pop_stack();
                self.pop_stack();
                self.emit_op(array_load_opcode(&element_ty));
                self.push_stack(VType::from_jtype(&element_ty));
                element_ty
            }
            Expr::ArrayInit { elements, .. } => {
                let element = JType::Object("java/lang/Object".into());
                self.emit_int(elements.len() as i32);
                self.emit_new_array(&element);
                self.emit_array_init_body(&element, elements);
                JType::Array(Box::new(element))
            }
            Expr::Instanceof { value, ty, .. } => {
                self.emit_expr(value);
                self.pop_stack();
                let target_name = match ty {
                    JType::Object(name) => name.clone(),
                    _ => ty.descriptor(),
                };
                let index = self.pool.class(&target_name);
                self.emit_u2(0xc1, index);
                self.push_stack(VType::Int);
                JType::Boolean
            }
            Expr::Unary { op, expr, .. } => self.emit_unary(*op, expr),
            Expr::Binary { .. } => self.emit_binary_expr(expr),
            Expr::Assign { op, lhs, rhs, .. } => self.emit_assignment(*op, lhs, rhs, false),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let result_ty = self.expr_type(expr);
                let else_label = self.new_label();
                let end_label = self.new_label();
                self.emit_cond_false(cond, else_label);
                self.emit_expr_as(then_expr, &result_ty);
                self.emit_goto(end_label);
                self.place_label(else_label);
                self.emit_expr_as(else_expr, &result_ty);
                self.place_label(end_label);
                result_ty
            }
            Expr::Cast { ty, expr, .. } => {
                let source_ty = self.expr_type(expr);
                self.emit_expr(expr);
                self.emit_cast_conversion(&source_ty, ty);
                ty.clone()
            }
        }
    }

    fn emit_expr_as(&mut self, expr: &Expr, target: &JType) {
        if let Expr::ArrayInit { elements, .. } = expr
            && let JType::Array(element) = target
        {
            self.emit_int(elements.len() as i32);
            self.emit_new_array(element);
            self.emit_array_init_body(element, elements);
            return;
        }
        let source = self.expr_type(expr);
        self.emit_expr(expr);
        self.convert_stack(&source, target);
    }

    fn emit_new_array(&mut self, element: &JType) {
        self.pop_stack();
        let array_ty = JType::Array(Box::new(element.clone()));
        let primitive_code = match element {
            JType::Boolean => Some(4u8),
            JType::Char => Some(5),
            JType::Float => Some(6),
            JType::Double => Some(7),
            JType::Byte => Some(8),
            JType::Short => Some(9),
            JType::Int => Some(10),
            JType::Long => Some(11),
            _ => None,
        };
        if let Some(code) = primitive_code {
            self.emit_u1(0xbc, code);
        } else {
            let class_name = match element {
                JType::Object(name) => name.clone(),
                _ => element.descriptor(),
            };
            let index = self.pool.class(&class_name);
            self.emit_u2(0xbd, index);
        }
        self.push_stack(VType::from_jtype(&array_ty));
    }

    fn emit_array_init_body(&mut self, element: &JType, elements: &[Expr]) {
        let array_ty = JType::Array(Box::new(element.clone()));
        let array_vtype = VType::from_jtype(&array_ty);
        for (index, value) in elements.iter().enumerate() {
            self.emit_op(0x59);
            self.push_stack(array_vtype.clone());
            self.emit_int(index as i32);
            self.emit_expr_as(value, element);
            self.pop_stack();
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_store_opcode(element));
        }
    }

    fn emit_expr_void(&mut self, expr: &Expr) {
        match expr {
            Expr::Assign { op, lhs, rhs, .. } => {
                self.emit_assignment(*op, lhs, rhs, true);
                return;
            }
            Expr::Unary {
                op: op @ (UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec),
                expr: inner,
                ..
            } => {
                self.emit_inc_dec(*op, inner, true);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        if ty != JType::Void {
            if ty.is_wide() {
                self.emit_op(0x58);
                self.pop_stack();
            } else {
                self.emit_op(0x57);
                self.pop_stack();
            }
        }
    }

    fn emit_arguments(&mut self, args: &[Expr], params: Option<&[JType]>) {
        for (index, arg) in args.iter().enumerate() {
            if let Some(param) = params.and_then(|params| params.get(index)) {
                self.emit_expr_as(arg, param);
            } else {
                let ty = self.emit_expr(arg);
                if ty.is_wide() {
                    // stack already tracks wide slots
                }
            }
        }
    }

    fn emit_int(&mut self, value: i32) {
        match value {
            -1 => self.emit_op(0x02),
            0..=5 => self.emit_op(0x03 + value as u8),
            -128..=127 => self.emit_u1(0x10, value as i8 as u8),
            -32768..=32767 => self.emit_u2(0x11, value as i16 as u16),
            _ => {
                let index = self.pool.integer(value);
                self.emit_ldc(index);
            }
        }
        self.push_stack(VType::Int);
    }

    fn emit_long(&mut self, value: i64) {
        match value {
            0 => self.emit_op(0x09),
            1 => self.emit_op(0x0a),
            _ => {
                let index = self.pool.long(value);
                self.emit_u2(0x14, index);
            }
        }
        self.push_stack(VType::Long);
    }

    fn emit_float(&mut self, bits: u32) {
        if bits == 0 {
            self.emit_op(0x0b);
        } else if bits == 1.0f32.to_bits() {
            self.emit_op(0x0c);
        } else if bits == 2.0f32.to_bits() {
            self.emit_op(0x0d);
        } else {
            let index = self.pool.float(bits);
            self.emit_ldc(index);
        }
        self.push_stack(VType::Float);
    }

    fn emit_double(&mut self, bits: u64) {
        if bits == 0 {
            self.emit_op(0x0e);
        } else if bits == 1.0f64.to_bits() {
            self.emit_op(0x0f);
        } else {
            let index = self.pool.double(bits);
            self.emit_u2(0x14, index);
        }
        self.push_stack(VType::Double);
    }

    fn emit_load(&mut self, ty: &JType, slot: u16) {
        let value_type = VType::from_jtype(ty);
        let opcode = if ty.is_int_like() || ty == &JType::Boolean {
            if slot <= 3 {
                self.emit_op(0x1a + slot as u8);
            } else {
                self.emit_u1(0x15, slot as u8);
            }
            VType::Int
        } else if *ty == JType::Long {
            if slot <= 3 {
                self.emit_op(0x1e + slot as u8);
            } else {
                self.emit_u1(0x16, slot as u8);
            }
            VType::Long
        } else if *ty == JType::Float {
            if slot <= 3 {
                self.emit_op(0x22 + slot as u8);
            } else {
                self.emit_u1(0x17, slot as u8);
            }
            VType::Float
        } else if *ty == JType::Double {
            if slot <= 3 {
                self.emit_op(0x26 + slot as u8);
            } else {
                self.emit_u1(0x18, slot as u8);
            }
            VType::Double
        } else {
            if slot <= 3 {
                self.emit_op(0x2a + slot as u8);
            } else {
                self.emit_u1(0x19, slot as u8);
            }
            VType::Object(
                ty.class_name()
                    .map_or_else(|| ty.descriptor(), ToString::to_string),
            )
        };
        self.push_stack(if value_type == VType::Null {
            VType::Null
        } else {
            value_type
        });
        let _ = opcode;
    }

    fn emit_store(&mut self, ty: &JType, slot: u16) {
        if ty.is_int_like() || *ty == JType::Boolean {
            if slot <= 3 {
                self.emit_op(0x3b + slot as u8);
            } else {
                self.emit_u1(0x36, slot as u8);
            }
        } else if *ty == JType::Long {
            if slot <= 3 {
                self.emit_op(0x3f + slot as u8);
            } else {
                self.emit_u1(0x37, slot as u8);
            }
        } else if *ty == JType::Float {
            if slot <= 3 {
                self.emit_op(0x43 + slot as u8);
            } else {
                self.emit_u1(0x38, slot as u8);
            }
        } else if *ty == JType::Double {
            if slot <= 3 {
                self.emit_op(0x47 + slot as u8);
            } else {
                self.emit_u1(0x39, slot as u8);
            }
        } else {
            if slot <= 3 {
                self.emit_op(0x4b + slot as u8);
            } else {
                self.emit_u1(0x3a, slot as u8);
            }
        }
        self.pop_stack();
    }

    fn convert_stack(&mut self, from: &JType, to: &JType) {
        if from == to || from == &JType::Void || to == &JType::Void {
            if from != to && !from.is_int_like() && !to.is_int_like() {
                // Reference widening/narrowing needs no bytecode.
            }
            if from.is_int_like() && to.is_int_like() {
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Int;
                }
            }
            return;
        }
        if from.is_int_like() && to.is_int_like() {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        let opcode = match (from, to) {
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Long,
            ) => Some(0x85),
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Float,
            ) => Some(0x86),
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Double,
            ) => Some(0x87),
            (
                JType::Long,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x88),
            (JType::Long, JType::Float) => Some(0x89),
            (JType::Long, JType::Double) => Some(0x8a),
            (
                JType::Float,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x8b),
            (JType::Float, JType::Long) => Some(0x8c),
            (JType::Float, JType::Double) => Some(0x8d),
            (
                JType::Double,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x8e),
            (JType::Double, JType::Long) => Some(0x8f),
            (JType::Double, JType::Float) => Some(0x90),
            _ => None,
        };
        if let Some(opcode) = opcode {
            self.emit_op(opcode);
            self.pop_stack();
            self.push_stack(VType::from_jtype(to));
        } else if from.is_int_like() {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
        }
    }

    // ------------------------------------------------------------------
    // Operators and conditions
    // ------------------------------------------------------------------

    fn emit_binary_expr(&mut self, expr: &Expr) -> JType {
        if let Expr::Binary { op, lhs, rhs, .. } = expr
            && *op == BinOp::Add
            && (is_string(&self.expr_type(lhs)) || is_string(&self.expr_type(rhs)))
        {
            return self.emit_string_concat(lhs, rhs);
        }
        if let Expr::Binary { op, lhs, rhs, .. } = expr {
            match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::AndAnd
                | BinOp::OrOr => {
                    let false_label = self.new_label();
                    let end_label = self.new_label();
                    self.emit_cond_false(expr, false_label);
                    self.emit_op(0x04);
                    self.push_stack(VType::Int);
                    self.emit_goto(end_label);
                    self.place_label(false_label);
                    self.emit_op(0x03);
                    self.push_stack(VType::Int);
                    self.place_label(end_label);
                    return JType::Boolean;
                }
                _ => {}
            }
            let result_ty = self.expr_type(expr);
            if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Ushr) {
                let lhs_ty = self.expr_type(lhs);
                let result_ty = if lhs_ty == JType::Long {
                    JType::Long
                } else {
                    JType::Int
                };
                self.emit_expr_as(lhs, &result_ty);
                let rhs_ty = self.expr_type(rhs);
                self.emit_expr(rhs);
                if rhs_ty == JType::Long {
                    self.convert_stack(&rhs_ty, &JType::Int);
                }
                // Shift amount is int; stack top is int.
                self.pop_stack(); // shift amount
                let lhs_stack = self.pop_stack();
                let opcode = match (op, &result_ty) {
                    (BinOp::Shl, JType::Long) => 0x79,
                    (BinOp::Shr, JType::Long) => 0x7b,
                    (BinOp::Ushr, JType::Long) => 0x7d,
                    (BinOp::Shl, _) => 0x78,
                    (BinOp::Shr, _) => 0x7a,
                    (BinOp::Ushr, _) => 0x7c,
                    _ => unreachable!(),
                };
                let _ = lhs_stack;
                self.emit_op(opcode);
                self.push_stack(VType::from_jtype(&result_ty));
                return result_ty;
            }
            let left_ty = self.expr_type(lhs);
            let right_ty = self.expr_type(rhs);
            if matches!(op, BinOp::And | BinOp::Or | BinOp::Xor)
                && left_ty == JType::Boolean
                && right_ty == JType::Boolean
            {
                self.emit_expr(lhs);
                self.emit_expr(rhs);
                self.pop_stack();
                self.pop_stack();
                let opcode = match op {
                    BinOp::And => 0x7e,
                    BinOp::Or => 0x80,
                    BinOp::Xor => 0x82,
                    _ => unreachable!(),
                };
                self.emit_op(opcode);
                self.push_stack(VType::Int);
                return JType::Boolean;
            }
            self.emit_expr_as(lhs, &result_ty);
            self.emit_expr_as(rhs, &result_ty);
            self.pop_stack();
            self.pop_stack();
            let opcode = binary_opcode(*op, &result_ty);
            self.emit_op(opcode);
            self.push_stack(VType::from_jtype(&result_ty));
            return result_ty;
        }
        JType::Int
    }

    fn emit_string_concat(&mut self, lhs: &Expr, rhs: &Expr) -> JType {
        let mut parts: Vec<&Expr> = Vec::new();
        self.flatten_concat(lhs, &mut parts);
        self.flatten_concat(rhs, &mut parts);
        let all_const = parts.iter().all(|part| matches!(part, Expr::StringLit(..)));
        if all_const {
            let mut combined = String::new();
            for part in parts {
                if let Expr::StringLit(value, _) = part {
                    combined.push_str(value);
                }
            }
            let index = self.pool.string(&combined);
            self.emit_ldc(index);
            self.push_stack(VType::Object("java/lang/String".into()));
            return JType::Object("java/lang/String".into());
        }
        let mut recipe = String::new();
        let mut arg_exprs: Vec<&Expr> = Vec::new();
        let mut arg_types: Vec<JType> = Vec::new();
        for part in parts {
            match part {
                Expr::StringLit(value, _) => recipe.push_str(value),
                other => {
                    recipe.push('\u{0001}');
                    arg_exprs.push(other);
                    arg_types.push(self.expr_type(other));
                }
            }
        }
        for (arg, ty) in arg_exprs.iter().zip(&arg_types) {
            self.emit_expr(arg);
            let actual = self.expr_type(arg);
            if actual != *ty {
                self.convert_stack(&actual, ty);
            }
        }
        let mut descriptor = String::from("(");
        for ty in &arg_types {
            descriptor.push_str(&ty.descriptor());
        }
        descriptor.push_str(")Ljava/lang/String;");
        let bootstrap_index = self.bootstraps.len() as u16;
        self.bootstraps.push(BootstrapMethod { recipe });
        let indy =
            self.pool
                .invoke_dynamic(bootstrap_index, "makeConcatWithConstants", &descriptor);
        for _ in &arg_types {
            self.pop_stack();
        }
        self.emit_u2(0xba, indy);
        self.code.extend_from_slice(&[0, 0]);
        self.push_stack(VType::Object("java/lang/String".into()));
        JType::Object("java/lang/String".into())
    }

    fn flatten_concat<'b>(&self, expr: &'b Expr, parts: &mut Vec<&'b Expr>) {
        if let Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        } = expr
        {
            if is_string(&self.expr_type(lhs)) {
                self.flatten_concat(lhs, parts);
            } else {
                parts.push(lhs);
            }
            if is_string(&self.expr_type(rhs)) {
                self.flatten_concat(rhs, parts);
            } else {
                parts.push(rhs);
            }
        } else {
            parts.push(expr);
        }
    }

    fn emit_unary(&mut self, op: UnaryOp, expr: &Expr) -> JType {
        match op {
            UnaryOp::Plus => {
                let ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_int_like() { JType::Int } else { ty }
            }
            UnaryOp::Minus => {
                if let Expr::IntLit(value, _) = expr {
                    self.emit_int(value.wrapping_neg());
                    return JType::Int;
                }
                if let Expr::LongLit(value, _) = expr {
                    self.emit_long(value.wrapping_neg());
                    return JType::Long;
                }
                if let Expr::FloatLit(bits, _) = expr {
                    self.emit_float(bits ^ 0x8000_0000);
                    return JType::Float;
                }
                if let Expr::DoubleLit(bits, _) = expr {
                    self.emit_double(bits ^ 0x8000_0000_0000_0000);
                    return JType::Double;
                }
                let ty = self.expr_type(expr);
                let promoted = if ty.is_int_like() { JType::Int } else { ty };
                self.emit_expr(expr);
                if promoted == JType::Int && self.expr_type(expr) != JType::Int {
                    self.convert_stack(&self.expr_type(expr), &JType::Int);
                }
                self.pop_stack();
                let opcode = match promoted {
                    JType::Int => 0x74,
                    JType::Long => 0x75,
                    JType::Float => 0x76,
                    JType::Double => 0x77,
                    _ => 0x74,
                };
                self.emit_op(opcode);
                self.push_stack(VType::from_jtype(&promoted));
                promoted
            }
            UnaryOp::Not => {
                let false_label = self.new_label();
                let end_label = self.new_label();
                self.emit_cond_false(
                    &Expr::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(expr.clone()),
                        line: expr.line(),
                    },
                    false_label,
                );
                self.emit_op(0x04);
                self.push_stack(VType::Int);
                self.emit_goto(end_label);
                self.place_label(false_label);
                self.emit_op(0x03);
                self.push_stack(VType::Int);
                self.place_label(end_label);
                JType::Boolean
            }
            UnaryOp::BitNot => {
                let ty = self.expr_type(expr);
                let promoted = if ty.is_int_like() {
                    JType::Int
                } else {
                    ty.clone()
                };
                self.emit_expr(expr);
                if promoted == JType::Int && ty != JType::Int {
                    self.convert_stack(&ty, &JType::Int);
                }
                self.emit_int(-1);
                if promoted == JType::Long {
                    self.pop_stack();
                    self.emit_op(0x83); // lxor
                    self.pop_stack();
                    self.push_stack(VType::Long);
                } else {
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(0x82); // ixor
                    self.push_stack(VType::Int);
                }
                promoted
            }
            UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                self.emit_inc_dec(op, expr, false)
            }
        }
    }

    fn emit_inc_dec(&mut self, op: UnaryOp, expr: &Expr, void_context: bool) -> JType {
        let delta: i32 = if matches!(op, UnaryOp::PreDec | UnaryOp::PostDec) {
            -1
        } else {
            1
        };
        let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
        match expr {
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    if ty.is_int_like() || ty == JType::Boolean {
                        if is_post && !void_context {
                            self.emit_load(&ty, slot);
                        }
                        self.emit_u1(0x84, slot as u8);
                        self.code.push(delta as i8 as u8);
                        if !is_post && !void_context {
                            self.emit_load(&ty, slot);
                        }
                        return ty;
                    }
                    if void_context {
                        // read, add, store for non-int locals
                        self.emit_load(&ty, slot);
                        self.emit_int(delta);
                        self.emit_binary_opcode_for_type(
                            if delta < 0 { BinOp::Sub } else { BinOp::Add },
                            &ty,
                        );
                        self.emit_store(&ty, slot);
                        return ty;
                    }
                    self.emit_load(&ty, slot);
                    if is_post {
                        // duplicate old value while computing new
                        // only handle 1-slot types
                        self.emit_op(0x59);
                        self.push_stack(VType::from_jtype(&ty));
                        self.emit_int(delta);
                        self.emit_binary_opcode_for_type(
                            if delta < 0 { BinOp::Sub } else { BinOp::Add },
                            &ty,
                        );
                        self.emit_store(&ty, slot);
                        return ty;
                    }
                    self.emit_int(delta);
                    self.emit_binary_opcode_for_type(
                        if delta < 0 { BinOp::Sub } else { BinOp::Add },
                        &ty,
                    );
                    self.emit_store(&ty, slot);
                    self.emit_load(&ty, slot);
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return self.emit_field_inc_dec(&field, None, delta, is_post, void_context);
                }
                JType::Int
            }
            Expr::Field { receiver, name, .. } => {
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    return self.emit_field_inc_dec(
                        &field,
                        Some(receiver.as_ref()),
                        delta,
                        is_post,
                        void_context,
                    );
                }
                JType::Int
            }
            _ => JType::Int,
        }
    }

    fn emit_field_inc_dec(
        &mut self,
        field: &FieldInfo,
        receiver: Option<&Expr>,
        delta: i32,
        is_post: bool,
        void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        let is_static = field.flags & ACC_STATIC != 0;
        let owner = receiver.map_or_else(
            || self.class.internal_name.clone(),
            |recv| self.field_site_owner(recv, field),
        );
        if is_static {
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            self.emit_u2(0xb2, index);
            self.push_stack(VType::from_jtype(&field.ty));
            if is_post && !void_context {
                self.emit_op(0x59);
                self.push_stack(VType::from_jtype(&field.ty));
            }
            self.emit_int(delta);
            self.emit_binary_opcode_for_type(
                if delta < 0 { BinOp::Sub } else { BinOp::Add },
                &field.ty,
            );
            let index = self.pool.fieldref(&owner, &field.name, &descriptor);
            if !(is_post && !void_context) {
                self.pop_stack();
                self.emit_u2(0xb3, index);
            } else {
                // stack has old, new; putstatic consumes new leaving old
                // putstatic pops new (top)
                let new_ty = self.pop_stack();
                self.pop_stack();
                self.emit_u2(0xb3, index);
                self.push_stack(new_ty);
            }
            return field.ty.clone();
        }
        let recv = receiver;
        if let Some(recv_expr) = recv
            && !is_static
        {
            self.emit_expr(recv_expr);
        }
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if is_post && !void_context {
            // receiver -> dup -> getfield gives [receiver, old]
            self.emit_op(0x59);
            self.push_stack(VType::Object(field.owner.clone()));
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
            // copy old below receiver for return? simple fallback: use dup_x1
            let old_ty = VType::from_jtype(&field.ty);
            let _ = old_ty;
        } else {
            self.emit_op(0x59);
            self.push_stack(VType::Object(field.owner.clone()));
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
        }
        self.emit_int(delta);
        self.emit_binary_opcode_for_type(
            if delta < 0 { BinOp::Sub } else { BinOp::Add },
            &field.ty,
        );
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if void_context || !is_post {
            if !is_post && !void_context {
                // leave new value on stack; duplicate value for putfield: stack
                // layout [old?] not implemented precisely
            }
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        } else {
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        }
        field.ty.clone()
    }

    fn emit_binary_opcode_for_type(&mut self, op: BinOp, ty: &JType) {
        let promoted = if ty.is_int_like() {
            JType::Int
        } else {
            ty.clone()
        };
        self.pop_stack();
        self.pop_stack();
        let opcode = binary_opcode(op, &promoted);
        self.emit_op(opcode);
        self.push_stack(VType::from_jtype(&promoted));
    }

    fn emit_assignment(
        &mut self,
        op: AssignOp,
        lhs: &Expr,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        match lhs {
            Expr::Name(name, _) => {
                if let Some((slot, ty)) = self.active_local(name) {
                    if op == AssignOp::Assign {
                        if void_context {
                            self.emit_expr_as(rhs, &ty);
                            self.emit_store(&ty, slot);
                        } else {
                            self.emit_expr_as(rhs, &ty);
                            if ty.is_wide() {
                                self.emit_op(0x5a); // dup2
                                self.push_stack(VType::from_jtype(&ty));
                            } else {
                                self.emit_op(0x59); // dup
                                self.push_stack(VType::from_jtype(&ty));
                            }
                            self.emit_store(&ty, slot);
                        }
                        return ty;
                    }
                    if let Expr::IntLit(value, _) = rhs
                        && (ty.is_int_like() || ty == JType::Boolean)
                        && op != AssignOp::Assign
                    {
                        // javac uses iinc for int +=/-= constant.
                        if matches!(op, AssignOp::AddAssign | AssignOp::SubAssign) {
                            let delta = if op == AssignOp::AddAssign {
                                *value
                            } else {
                                value.wrapping_neg()
                            };
                            if (-128..=127).contains(&delta) {
                                if !void_context {
                                    self.emit_load(&ty, slot);
                                }
                                self.emit_u1(0x84, slot as u8);
                                self.code.push(delta as i8 as u8);
                                if !void_context {
                                    self.emit_load(&ty, slot);
                                }
                                return ty;
                            }
                        }
                    }
                    self.emit_load(&ty, slot);
                    self.emit_expr(rhs);
                    let op_bin = assign_to_binop(op);
                    let promoted = if ty.is_int_like() {
                        JType::Int
                    } else {
                        ty.clone()
                    };
                    self.emit_binary_opcode_for_type(op_bin, &promoted);
                    self.convert_stack(&promoted, &ty);
                    if void_context {
                        self.emit_store(&ty, slot);
                    } else {
                        if ty.is_wide() {
                            self.emit_op(0x5a);
                            self.push_stack(VType::from_jtype(&ty));
                        } else {
                            self.emit_op(0x59);
                            self.push_stack(VType::from_jtype(&ty));
                        }
                        self.emit_store(&ty, slot);
                    }
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    let owner = self.class.internal_name.clone();
                    return self.emit_field_assignment(field, owner, op, rhs, void_context);
                }
                JType::Int
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                if op == AssignOp::Assign {
                    self.emit_expr(array);
                    self.emit_expr_as(index, &JType::Int);
                    self.emit_expr_as(rhs, &element);
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(array_store_opcode(&element));
                    return element;
                }
                element
            }
            Expr::Field { receiver, name, .. } => {
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let owner = self.field_site_owner(receiver, &field);
                    if field.flags & ACC_STATIC != 0 {
                        return self.emit_field_assignment(field, owner, op, rhs, void_context);
                    }
                    if op == AssignOp::Assign {
                        let descriptor = field.ty.descriptor();
                        self.emit_expr(receiver);
                        self.emit_expr_as(rhs, &field.ty);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, index);
                        return field.ty;
                    }
                    // Compound field assignment: this.field op= rhs
                    if matches!(receiver.as_ref(), Expr::This(_)) {
                        let descriptor = field.ty.descriptor();
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.emit_op(0x2a);
                        self.push_stack(VType::Object(self.class.internal_name.clone()));
                        self.emit_op(0x59);
                        self.push_stack(VType::Object(self.class.internal_name.clone()));
                        self.pop_stack();
                        self.emit_u2(0xb4, index);
                        self.push_stack(VType::from_jtype(&field.ty));
                        self.emit_expr(rhs);
                        let bin = assign_to_binop(op);
                        let promoted = if field.ty.is_int_like() {
                            JType::Int
                        } else {
                            field.ty.clone()
                        };
                        self.emit_binary_opcode_for_type(bin, &promoted);
                        self.convert_stack(&promoted, &field.ty);
                        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, index);
                        return field.ty;
                    }
                    return field.ty;
                }
                JType::Int
            }
            _ => JType::Int,
        }
    }

    fn emit_field_assignment(
        &mut self,
        field: FieldInfo,
        owner: String,
        op: AssignOp,
        rhs: &Expr,
        _void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        if field.flags & ACC_STATIC != 0 {
            if op == AssignOp::Assign {
                self.emit_expr_as(rhs, &field.ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.pop_stack();
                self.emit_u2(0xb3, index);
            } else {
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.emit_u2(0xb2, index);
                self.push_stack(VType::from_jtype(&field.ty));
                self.emit_expr(rhs);
                let bin = assign_to_binop(op);
                let promoted = if field.ty.is_int_like() {
                    JType::Int
                } else {
                    field.ty.clone()
                };
                self.emit_binary_opcode_for_type(bin, &promoted);
                self.convert_stack(&promoted, &field.ty);
                let index = self.pool.fieldref(&owner, &field.name, &descriptor);
                self.pop_stack();
                self.emit_u2(0xb3, index);
            }
            return field.ty;
        }
        // Instance field via implicit this (Name expression).
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        if op == AssignOp::Assign {
            self.emit_op(0x2a);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.emit_expr_as(rhs, &field.ty);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        } else {
            self.emit_op(0x2a);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.emit_op(0x59);
            self.push_stack(VType::Object(self.class.internal_name.clone()));
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::from_jtype(&field.ty));
            self.emit_expr(rhs);
            let bin = assign_to_binop(op);
            let promoted = if field.ty.is_int_like() {
                JType::Int
            } else {
                field.ty.clone()
            };
            self.emit_binary_opcode_for_type(bin, &promoted);
            self.convert_stack(&promoted, &field.ty);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, index);
        }
        field.ty
    }

    fn emit_call(&mut self, callee: &Expr, args: &[Expr]) -> JType {
        // Constructor chaining super(...)/this(...) is handled in constructors;
        // if encountered elsewhere, compile as a no-op void call.
        if let Expr::Super(_) | Expr::This(_) = callee {
            return JType::Void;
        }
        if let Some((info, kind)) = self.resolve_call(callee, args) {
            match callee {
                Expr::Name(..) => {
                    if kind != CallKind::Static {
                        self.emit_op(0x2a);
                        self.push_stack(VType::Object(self.class.internal_name.clone()));
                    }
                    self.emit_arguments(args, Some(&info.params));
                }
                Expr::Field { receiver, .. } => {
                    if kind != CallKind::Static {
                        self.emit_expr(receiver);
                    } else {
                        // static method called via class name; nothing to push
                    }
                    self.emit_arguments(args, Some(&info.params));
                }
                _ => {}
            }
            let owner = self.call_site_owner(callee, &info);
            let methodref = self.pool.methodref(&owner, &info.name, &info.descriptor);
            let pop_count = args.len() + usize::from(kind != CallKind::Static);
            for _ in 0..pop_count {
                self.pop_stack();
            }
            let opcode = match kind {
                CallKind::Static => 0xb8,
                CallKind::Special => 0xb7,
                CallKind::Virtual => 0xb6,
            };
            self.emit_u2(opcode, methodref);
            if info.return_ty != JType::Void {
                self.push_stack(VType::from_jtype(&info.return_ty));
            }
            info.return_ty
        } else {
            // Unknown method: emit arguments as side effects and return void.
            for arg in args {
                self.emit_expr_void(arg);
            }
            JType::Void
        }
    }

    fn emit_cast_conversion(&mut self, from: &JType, to: &JType) {
        if from == to {
            return;
        }
        if from.is_int_like() && to.is_int_like() {
            let opcode = match to {
                JType::Byte => Some(0x91),
                JType::Char => Some(0x92),
                JType::Short => Some(0x93),
                _ => None,
            };
            if let Some(opcode) = opcode {
                self.emit_op(opcode);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        if from.is_int_like() && matches!(to, JType::Long | JType::Float | JType::Double) {
            self.convert_stack(from, to);
            return;
        }
        if to.is_int_like() && matches!(from, JType::Long | JType::Float | JType::Double) {
            let opcode = match from {
                JType::Long => 0x88,
                JType::Float => 0x8b,
                JType::Double => 0x8e,
                _ => return,
            };
            self.emit_op(opcode);
            self.pop_stack();
            self.push_stack(VType::Int);
            if matches!(to, JType::Byte | JType::Char | JType::Short) {
                let opcode = match to {
                    JType::Byte => 0x91,
                    JType::Char => 0x92,
                    JType::Short => 0x93,
                    _ => 0,
                };
                self.emit_op(opcode);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        if matches!(from, JType::Long | JType::Float | JType::Double)
            && matches!(to, JType::Long | JType::Float | JType::Double)
        {
            self.convert_stack(from, to);
            return;
        }
        if to.is_reference() && from.is_reference() && from != to {
            let target_descriptor = to.descriptor();
            let target_name = match to {
                JType::Object(name) => name.as_str(),
                _ => target_descriptor.as_str(),
            };
            let class_index = self.pool.class(target_name);
            self.emit_u2(0xc0, class_index); // checkcast
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
        }
    }

    // ------------------------------------------------------------------
    // Conditions
    // ------------------------------------------------------------------

    fn emit_cond_false(&mut self, expr: &Expr, target: usize) {
        match expr {
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    self.emit_cond_false(lhs, target);
                    self.emit_cond_false(rhs, target);
                }
                BinOp::OrOr => {
                    let skip_rhs = self.new_label();
                    self.emit_cond_true(lhs, skip_rhs);
                    self.emit_cond_false(rhs, target);
                    self.place_label(skip_rhs);
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, false, target);
                }
                _ => {
                    self.emit_expr(expr);
                    self.pop_stack();
                    self.emit_branch(0x99, target); // ifeq
                }
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => self.emit_cond_true(inner, target),
            _ => {
                self.emit_expr(expr);
                self.pop_stack();
                self.emit_branch(0x99, target); // ifeq
            }
        }
    }

    fn emit_cond_true(&mut self, expr: &Expr, target: usize) {
        match expr {
            Expr::Binary { op, lhs, rhs, .. } => match op {
                BinOp::AndAnd => {
                    let skip = self.new_label();
                    self.emit_cond_false(lhs, skip);
                    self.emit_cond_true(rhs, target);
                    self.place_label(skip);
                }
                BinOp::OrOr => {
                    self.emit_cond_true(lhs, target);
                    self.emit_cond_true(rhs, target);
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    self.emit_compare_branch(lhs, rhs, *op, true, target);
                }
                _ => {
                    self.emit_expr(expr);
                    self.pop_stack();
                    self.emit_branch(0x9a, target); // ifne
                }
            },
            Expr::Unary {
                op: UnaryOp::Not,
                expr: inner,
                ..
            } => self.emit_cond_false(inner, target),
            _ => {
                self.emit_expr(expr);
                self.pop_stack();
                self.emit_branch(0x9a, target); // ifne
            }
        }
    }

    fn emit_compare_branch(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        op: BinOp,
        jump_on_true: bool,
        target: usize,
    ) {
        let lhs_ty = self.expr_type(lhs);
        let rhs_ty = self.expr_type(rhs);
        // Reference equality / null checks.
        if matches!(op, BinOp::Eq | BinOp::Ne) && (lhs_ty.is_reference() || rhs_ty.is_reference()) {
            if matches!(rhs, Expr::NullLit(_)) || matches!(lhs, Expr::NullLit(_)) {
                let (value, is_lhs_null) = if matches!(rhs, Expr::NullLit(_)) {
                    (lhs, false)
                } else {
                    (rhs, true)
                };
                let _ = is_lhs_null;
                self.emit_expr(value);
                self.pop_stack();
                let true_opcode = if op == BinOp::Eq { 0xc6 } else { 0xc7 }; // ifnull / ifnonnull
                let false_opcode = if op == BinOp::Eq { 0xc7 } else { 0xc6 };
                let opcode = if jump_on_true {
                    true_opcode
                } else {
                    false_opcode
                };
                self.emit_branch(opcode, target);
                return;
            }
            self.emit_expr(lhs);
            self.emit_expr(rhs);
            self.pop_stack();
            self.pop_stack();
            let opcode = match (op, jump_on_true) {
                (BinOp::Eq, true) | (BinOp::Ne, false) => 0xa5, // if_acmpeq
                _ => 0xa6,                                      // if_acmpne
            };
            self.emit_branch(opcode, target);
            return;
        }
        let operand_ty = numeric_promote(&lhs_ty, &rhs_ty);
        if matches!(operand_ty, JType::Long | JType::Float | JType::Double) {
            self.emit_expr_as(lhs, &operand_ty);
            self.emit_expr_as(rhs, &operand_ty);
            self.pop_stack();
            self.pop_stack();
            let compare_opcode = match (&operand_ty, op) {
                (JType::Long, _) => 0x94,                       // lcmp
                (JType::Float, BinOp::Lt | BinOp::Le) => 0x96,  // fcmpg
                (JType::Float, _) => 0x95,                      // fcmpl
                (JType::Double, BinOp::Lt | BinOp::Le) => 0x98, // dcmpg
                (JType::Double, _) => 0x97,                     // dcmpl
                _ => 0x94,
            };
            self.emit_op(compare_opcode);
            self.push_stack(VType::Int);
            self.pop_stack();
            let branch_opcode = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch_opcode, target);
            return;
        }
        // int-like comparison.
        let lhs_zero = matches!(lhs, Expr::IntLit(0, _));
        let rhs_zero = matches!(rhs, Expr::IntLit(0, _));
        if lhs_zero && !rhs_zero {
            self.emit_expr(rhs);
            self.pop_stack();
            let swapped = swap_comparison(op);
            let branch = single_branch_opcode(swapped, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        if rhs_zero && !lhs_zero {
            self.emit_expr(lhs);
            self.pop_stack();
            let branch = single_branch_opcode(op, jump_on_true);
            self.emit_branch(branch, target);
            return;
        }
        self.emit_expr(lhs);
        self.emit_expr(rhs);
        self.pop_stack();
        self.pop_stack();
        let opcode = match (op, jump_on_true) {
            (BinOp::Eq, true) | (BinOp::Ne, false) => 0x9f,
            (BinOp::Ne, true) | (BinOp::Eq, false) => 0xa0,
            (BinOp::Lt, true) | (BinOp::Ge, false) => 0xa1,
            (BinOp::Ge, true) | (BinOp::Lt, false) => 0xa2,
            (BinOp::Gt, true) | (BinOp::Le, false) => 0xa3,
            (BinOp::Le, true) | (BinOp::Gt, false) => 0xa4,
            _ => 0x9f,
        };
        self.emit_branch(opcode, target);
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn emit_block(&mut self, block: &Block) {
        self.push_scope();
        self.emit_block_contents(block);
        self.pop_scope();
    }

    fn emit_block_contents(&mut self, block: &Block) {
        self.emit_statements_no_scope(&block.statements);
    }

    fn emit_statements_no_scope(&mut self, statements: &[Stmt]) {
        for statement in statements {
            if !self.reachable {
                break;
            }
            self.emit_stmt(statement);
        }
    }

    fn emit_stmt(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Block(block) => self.emit_block(block),
            Stmt::LocalVar {
                ty,
                declarations,
                line,
            } => {
                for declaration in declarations {
                    self.set_line(declaration.line.max(*line));
                    if let Some(init) = &declaration.init {
                        let init_ty = self.expr_type(init);
                        let declared_ty = if is_var_type(ty) {
                            init_ty.clone()
                        } else {
                            ty.clone()
                        };
                        if is_var_type(ty) {
                            self.emit_expr(init);
                        } else {
                            self.emit_expr_as(init, &declared_ty);
                        }
                        let slot = self.allocate_slot(declared_ty.slots());
                        self.emit_store(&declared_ty, slot);
                        let start = self.code.len() as u32;
                        self.declare_local(&declaration.name, declared_ty, slot, start);
                    } else {
                        let slot = self.allocate_slot(ty.slots());
                        let start = self.code.len() as u32;
                        self.declare_local(&declaration.name, ty.clone(), slot, start);
                    }
                }
            }
            Stmt::Expr { expr, line } => {
                self.set_line(*line);
                self.emit_expr_void(expr);
            }
            Stmt::Return { value, line } => {
                self.set_line(*line);
                if let Some(value) = value {
                    let return_ty = self.method.return_ty.clone();
                    self.emit_expr_as(value, &return_ty);
                    self.pop_stack();
                    let opcode = return_opcode(&return_ty);
                    self.emit_op(opcode);
                } else {
                    self.emit_op(0xb1);
                }
                self.reachable = false;
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                line,
            } => {
                self.set_line(cond.line().max(*line));
                let else_label = self.new_label();
                self.emit_cond_false(cond, else_label);
                self.emit_stmt(then_branch);
                let then_completes = self.reachable;
                if let Some(else_branch) = else_branch {
                    let end_label = self.new_label();
                    if then_completes {
                        self.emit_goto(end_label);
                    }
                    self.place_label(else_label);
                    self.emit_stmt(else_branch);
                    if then_completes {
                        self.place_label(end_label);
                    }
                } else {
                    self.place_label(else_label);
                }
            }
            Stmt::While { cond, body, line } => {
                let head = self.new_label();
                let end = self.new_label();
                self.place_label(head);
                self.set_line(cond.line().max(*line));
                self.emit_cond_false(cond, end);
                self.loops.push(LoopContext {
                    break_label: end,
                    continue_label: head,
                });
                self.emit_stmt(body);
                self.loops.pop();
                if self.reachable {
                    self.emit_goto(head);
                }
                self.place_label(end);
            }
            Stmt::DoWhile { body, cond, line } => {
                let body_label = self.new_label();
                let end_label = self.new_label();
                self.place_label(body_label);
                self.loops.push(LoopContext {
                    break_label: end_label,
                    continue_label: body_label,
                });
                self.emit_stmt(body);
                self.loops.pop();
                if self.reachable {
                    self.set_line(cond.line().max(*line));
                    self.emit_cond_true(cond, body_label);
                }
                self.place_label(end_label);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                line,
            } => {
                self.push_scope();
                for statement in init {
                    self.emit_stmt(statement);
                }
                let head = self.new_label();
                let update_label = self.new_label();
                let end = self.new_label();
                self.place_label(head);
                if let Some(cond) = cond {
                    self.set_line(cond.line().max(*line));
                    self.emit_cond_false(cond, end);
                }
                self.loops.push(LoopContext {
                    break_label: end,
                    continue_label: update_label,
                });
                self.emit_stmt(body);
                self.loops.pop();
                if self.reachable {
                    self.place_label(update_label);
                    for expr in update {
                        self.set_line(expr.line());
                        self.emit_expr_void(expr);
                    }
                    self.emit_goto(head);
                }
                self.place_label(end);
                self.pop_scope();
            }
            Stmt::Break { line } => {
                self.set_line(*line);
                if let Some(loops) = self.loops.last() {
                    let target = loops.break_label;
                    self.emit_goto(target);
                }
            }
            Stmt::Continue { line } => {
                self.set_line(*line);
                if let Some(loops) = self.loops.last() {
                    let target = loops.continue_label;
                    self.emit_goto(target);
                }
            }
            Stmt::Empty => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallKind {
    Static,
    Virtual,
    Special,
}

fn constructor_call(statement: &Stmt) -> Option<(bool, &[Expr])> {
    let Stmt::Expr {
        expr: Expr::Call { callee, args, .. },
        ..
    } = statement
    else {
        return None;
    };
    match callee.as_ref() {
        Expr::Super(_) => Some((false, args)),
        Expr::This(_) => Some((true, args)),
        _ => None,
    }
}

fn first_line(statement: &Stmt) -> u32 {
    match statement {
        Stmt::Expr { line, .. } => *line,
        _ => 0,
    }
}

fn make_ctor_descriptor(arg_types: &[JType]) -> String {
    let mut descriptor = String::from("(");
    for ty in arg_types {
        descriptor.push_str(&ty.descriptor());
    }
    descriptor.push_str(")V");
    descriptor
}

fn is_string(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "java/lang/String" || name == "String")
}

fn is_var_type(ty: &JType) -> bool {
    matches!(ty, JType::Object(name) if name == "var")
}

fn numeric_promote(left: &JType, right: &JType) -> JType {
    if *left == JType::Double || *right == JType::Double {
        JType::Double
    } else if *left == JType::Float || *right == JType::Float {
        JType::Float
    } else if *left == JType::Long || *right == JType::Long {
        JType::Long
    } else {
        JType::Int
    }
}

fn binary_opcode(op: BinOp, ty: &JType) -> u8 {
    let base = match ty {
        JType::Long => 1,
        JType::Float => 2,
        JType::Double => 3,
        _ => 0,
    };
    // iadd=0x60, ladd=0x61, fadd=0x62, dadd=0x63; sub=0x64...
    0x60 + base
        + match op {
            BinOp::Add => 0x00,
            BinOp::Sub => 0x04,
            BinOp::Mul => 0x08,
            BinOp::Div => 0x0c,
            BinOp::Rem => 0x10,
            BinOp::And => 0x1e,
            BinOp::Or => 0x20,
            BinOp::Xor => 0x22,
            BinOp::Shl => 0x18,
            BinOp::Shr => 0x1a,
            BinOp::Ushr => 0x1c,
            _ => 0x00,
        }
}

fn assign_to_binop(op: AssignOp) -> BinOp {
    match op {
        AssignOp::AddAssign => BinOp::Add,
        AssignOp::SubAssign => BinOp::Sub,
        AssignOp::MulAssign => BinOp::Mul,
        AssignOp::DivAssign => BinOp::Div,
        AssignOp::RemAssign => BinOp::Rem,
        AssignOp::AndAssign => BinOp::And,
        AssignOp::OrAssign => BinOp::Or,
        AssignOp::XorAssign => BinOp::Xor,
        AssignOp::ShlAssign => BinOp::Shl,
        AssignOp::ShrAssign => BinOp::Shr,
        AssignOp::UshrAssign => BinOp::Ushr,
        AssignOp::Assign => BinOp::Add,
    }
}

fn single_branch_opcode(op: BinOp, jump_on_true: bool) -> u8 {
    match (op, jump_on_true) {
        (BinOp::Eq, true) | (BinOp::Ne, false) => 0x99, // ifeq
        (BinOp::Ne, true) | (BinOp::Eq, false) => 0x9a, // ifne
        (BinOp::Lt, true) | (BinOp::Ge, false) => 0x9b, // iflt
        (BinOp::Ge, true) | (BinOp::Lt, false) => 0x9c, // ifge
        (BinOp::Gt, true) | (BinOp::Le, false) => 0x9d, // ifgt
        (BinOp::Le, true) | (BinOp::Gt, false) => 0x9e, // less-or-equal branch
        _ => 0x99,
    }
}

fn swap_comparison(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        other => other,
    }
}

fn return_opcode(ty: &JType) -> u8 {
    if ty.is_int_like() || *ty == JType::Boolean {
        0xac
    } else if *ty == JType::Long {
        0xad
    } else if *ty == JType::Float {
        0xae
    } else if *ty == JType::Double {
        0xaf
    } else if *ty == JType::Void {
        0xb1
    } else {
        0xb0
    }
}

fn array_load_opcode(element: &JType) -> u8 {
    match element {
        JType::Boolean | JType::Byte => 0x33,
        JType::Char => 0x34,
        JType::Short => 0x35,
        JType::Int => 0x2e,
        JType::Long => 0x2f,
        JType::Float => 0x30,
        JType::Double => 0x31,
        _ => 0x32,
    }
}

fn array_store_opcode(element: &JType) -> u8 {
    match element {
        JType::Boolean | JType::Byte => 0x54,
        JType::Char => 0x55,
        JType::Short => 0x56,
        JType::Int => 0x4f,
        JType::Long => 0x50,
        JType::Float => 0x51,
        JType::Double => 0x52,
        _ => 0x53,
    }
}

fn builtin_print_stream(name: &str, args: &[JType]) -> Option<MethodInfo> {
    if !matches!(name, "println" | "print") {
        return None;
    }
    let descriptor = if args.is_empty() {
        if name == "println" {
            "()V".to_string()
        } else {
            return None;
        }
    } else {
        let arg = &args[0];
        let param = match arg {
            JType::Boolean => "(Z)V",
            JType::Byte | JType::Short | JType::Int => "(I)V",
            JType::Char => "(C)V",
            JType::Long => "(J)V",
            JType::Float => "(F)V",
            JType::Double => "(D)V",
            JType::Object(name) if name == "java/lang/String" => "(Ljava/lang/String;)V",
            JType::Array(element) if **element == JType::Char => "([C)V",
            _ => "(Ljava/lang/Object;)V",
        };
        param.to_string()
    };
    Some(MethodInfo {
        owner: "java/io/PrintStream".into(),
        name: name.into(),
        descriptor,
        flags: 0,
        return_ty: JType::Void,
        params: args.to_vec(),
        is_constructor: false,
    })
}

fn builtin_string_method(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let (descriptor, return_ty) = match (name, args.len()) {
        ("length", 0) => ("()I", JType::Int),
        ("charAt", 1) => ("(I)C", JType::Char),
        ("isEmpty", 0) => ("()Z", JType::Boolean),
        ("equals", 1) => ("(Ljava/lang/Object;)Z", JType::Boolean),
        ("equalsIgnoreCase", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("contains", 1) => ("(Ljava/lang/CharSequence;)Z", JType::Boolean),
        ("startsWith", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("endsWith", 1) => ("(Ljava/lang/String;)Z", JType::Boolean),
        ("toUpperCase", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("toLowerCase", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("trim", 0) | ("strip", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("toString", 0) => (
            "()Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("substring", 1) => (
            "(I)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("substring", 2) => (
            "(II)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        ("concat", 1) => (
            "(Ljava/lang/String;)Ljava/lang/String;",
            JType::Object("java/lang/String".into()),
        ),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/String".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty,
        params: args.to_vec(),
        is_constructor: false,
    })
}

fn builtin_object_method(name: &str, descriptor: &str) -> MethodInfo {
    MethodInfo {
        owner: "java/lang/Object".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: 0,
        return_ty: if name == "toString" {
            JType::Object("java/lang/String".into())
        } else {
            JType::Boolean
        },
        params: Vec::new(),
        is_constructor: false,
    }
}

fn builtin_math(name: &str, args: &[JType]) -> Option<MethodInfo> {
    let first = args.first()?;
    let (descriptor, return_ty) = match (name, first) {
        ("abs", JType::Long) => ("(J)J", JType::Long),
        ("abs", JType::Float) => ("(F)F", JType::Float),
        ("abs", JType::Double) => ("(D)D", JType::Double),
        ("abs", _) => ("(I)I", JType::Int),
        ("max" | "min", JType::Long) if args.len() == 2 => ("(JJ)J", JType::Long),
        ("max" | "min", JType::Float) if args.len() == 2 => ("(FF)F", JType::Float),
        ("max" | "min", JType::Double) if args.len() == 2 => ("(DD)D", JType::Double),
        ("max" | "min", _) if args.len() == 2 => ("(II)I", JType::Int),
        ("sqrt", _) => ("(D)D", JType::Double),
        ("pow", _) if args.len() == 2 => ("(DD)D", JType::Double),
        _ => return None,
    };
    Some(MethodInfo {
        owner: "java/lang/Math".into(),
        name: name.into(),
        descriptor: descriptor.into(),
        flags: ACC_STATIC,
        return_ty,
        params: args.to_vec(),
        is_constructor: false,
    })
}
