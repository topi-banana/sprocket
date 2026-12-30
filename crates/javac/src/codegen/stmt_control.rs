use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_return_stmt(&mut self, value: &Option<Expr>, line: &u32) {
        self.set_line(*line);
        let return_ty = self.method.return_ty.clone();
        let has_finalizers = !self.finalizers.is_empty();
        let needs_temp = self
            .finalizers
            .iter()
            .any(|frame| !matches!(frame.kind, FinalizerKind::Empty));
        if let Some(value) = value {
            self.emit_expr_as(value, &return_ty);
            if needs_temp {
                let temp_slot = self.allocate_slot(return_ty.slots());
                self.push_scope();
                let start_pc = self.code.len() as u32;
                self.declare_local("", return_ty.clone(), temp_slot, start_pc);
                self.emit_store(&return_ty, temp_slot);
                self.unwind_finalizers(0);
                self.set_line(*line);
                self.emit_load(&return_ty, temp_slot);
                self.pop_stack();
                let opcode = return_opcode(&return_ty);
                self.emit_op(opcode);
                self.end_finalizer_gaps(0);
                self.pop_scope();
            } else {
                self.pop_stack();
                if has_finalizers {
                    self.unwind_finalizers(0);
                }
                self.set_line(*line);
                let opcode = return_opcode(&return_ty);
                self.emit_op(opcode);
                if has_finalizers {
                    self.end_finalizer_gaps(0);
                }
            }
        } else {
            if has_finalizers {
                self.unwind_finalizers(0);
            }
            self.set_line(*line);
            self.emit_op(0xb1);
            if has_finalizers {
                self.end_finalizer_gaps(0);
            }
        }
        self.reachable = false;
    }

    pub(crate) fn emit_if_stmt(
        &mut self,
        cond: &Expr,
        then_branch: &Stmt,
        else_branch: &Option<Box<Stmt>>,
        line: &u32,
    ) {
        self.set_line(cond.line().max(*line));
        if let Some(condition) = self.eval_const_int(cond) {
            if condition != 0 {
                self.emit_stmt(then_branch);
            } else if let Some(else_branch) = else_branch {
                self.emit_stmt(else_branch);
            }
            return;
        }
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
            if then_completes && self.reachable {
                self.suppress_next_line = true;
            }
        }
    }

    pub(crate) fn emit_while_stmt(&mut self, cond: &Expr, body: &Stmt, line: &u32) {
        let head = self.new_label();
        let end = self.new_label();
        self.place_label(head);
        self.mark_frame_needed(head);
        self.set_line(cond.line().max(*line));
        self.emit_cond_false(cond, end);
        if self.reachable {
            self.loops.push(LoopContext {
                break_label: end,
                continue_label: Some(head),
                finalizer_depth: self.finalizers.len(),
                scope_depth: self.scopes.len(),
                is_switch: false,
            });
            self.emit_stmt(body);
            self.loops.pop();
            if self.reachable {
                let single_if_body = match body {
                    Stmt::If { .. } => true,
                    Stmt::Block(block) => {
                        block.statements.len() == 1
                            && matches!(block.statements[0], Stmt::If { .. })
                    }
                    _ => false,
                };
                if single_if_body {
                    self.emit_goto_try_exit(head);
                } else {
                    self.emit_goto_no_chain(head);
                }
            }
        }
        self.place_label(end);
    }

    pub(crate) fn emit_do_while_stmt(&mut self, body: &Stmt, cond: &Expr, line: &u32) {
        let body_label = self.new_label();
        let end_label = self.new_label();
        self.place_label(body_label);
        self.mark_frame_needed(body_label);
        self.loops.push(LoopContext {
            break_label: end_label,
            continue_label: Some(body_label),
            finalizer_depth: self.finalizers.len(),
            scope_depth: self.scopes.len(),
            is_switch: false,
        });
        self.emit_stmt(body);
        self.loops.pop();
        if self.reachable {
            self.set_line(cond.line().max(*line));
            self.emit_cond_true(cond, body_label);
        }
        self.place_label(end_label);
    }

    pub(crate) fn emit_for_stmt(
        &mut self,
        init: &[Stmt],
        cond: &Option<Expr>,
        update: &[Expr],
        body: &Stmt,
        line: &u32,
    ) {
        self.push_scope();
        for statement in init {
            self.emit_stmt(statement);
        }
        let head = self.new_label();
        let update_label = self.new_label();
        let end = self.new_label();
        self.place_label(head);
        self.mark_frame_needed(head);
        if let Some(cond) = cond {
            self.set_line(cond.line().max(*line));
            self.emit_cond_false(cond, end);
        }
        if self.reachable {
            let continue_label = if update.is_empty() {
                head
            } else {
                update_label
            };
            self.loops.push(LoopContext {
                break_label: end,
                continue_label: Some(continue_label),
                finalizer_depth: self.finalizers.len(),
                scope_depth: self.scopes.len(),
                is_switch: false,
            });
            self.emit_stmt(body);
            self.loops.pop();
            self.place_label(update_label);
            if self.reachable {
                for expr in update {
                    self.set_line(expr.line());
                    self.emit_expr_void(expr);
                }
                self.emit_goto_no_chain(head);
            }
        }
        self.place_label(end);
        self.pop_scope();
    }
}
