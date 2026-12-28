use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_stmt(&mut self, statement: &Stmt) {
        self.call_generic_cache.borrow_mut().clear();
        self.resolve_call_cache.borrow_mut().clear();
        let suppress_line = self.suppress_next_line;
        self.suppress_next_line = false;
        match statement {
            Stmt::Block(block) => self.emit_block(block),
            Stmt::LocalVar {
                ty,
                gtype_sig,
                declarations,
                line,
                flags,
            } => self.emit_local_var_stmt(ty, gtype_sig, declarations, line, flags),
            Stmt::Expr { expr, line } => {
                self.set_line(*line);
                self.emit_expr_void(expr);
            }
            Stmt::Return { value, line } => self.emit_return_stmt(value, line),
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                line,
            } => self.emit_if_stmt(cond, then_branch, else_branch, line),
            Stmt::While { cond, body, line } => self.emit_while_stmt(cond, body, line),
            Stmt::DoWhile { body, cond, line } => self.emit_do_while_stmt(body, cond, line),
            Stmt::For {
                init,
                cond,
                update,
                body,
                line,
            } => self.emit_for_stmt(init, cond, update, body, line),
            Stmt::EnhancedFor {
                var_name,
                var_ty,
                gtype_sig,
                iterable,
                body,
                line,
            } => self.emit_enhanced_for_stmt(var_name, var_ty, gtype_sig, iterable, body, line),
            Stmt::Assert {
                cond,
                message,
                line,
            } => self.emit_assert_stmt(cond, message, line),
            Stmt::Switch {
                selector,
                cases,
                line,
            } => self.emit_switch_stmt(selector, cases, line),
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
                end_line,
                line,
            } => self.emit_try_stmt(resources, body, catches, finally, end_line, line),
            Stmt::Break { line } => {
                if let Some(loops) = self.loops.last() {
                    let target = loops.break_label;
                    let depth = loops.finalizer_depth;
                    let scope_depth = loops.scope_depth;
                    let is_switch = loops.is_switch;
                    self.clear_locals_below_scope(scope_depth);
                    self.unwind_finalizers(depth);
                    if !suppress_line {
                        self.set_line(*line);
                    }
                    if is_switch {
                        self.emit_switch_break_goto(target);
                    } else {
                        self.emit_break_goto(target);
                    }
                    self.end_finalizer_gaps(depth);
                    self.reachable = false;
                } else {
                    self.set_line(*line);
                }
            }
            Stmt::Continue { line } => {
                if let Some((target, depth, scope_depth)) =
                    self.loops.iter().rev().find_map(|loops| {
                        loops
                            .continue_label
                            .map(|label| (label, loops.finalizer_depth, loops.scope_depth))
                    })
                {
                    self.clear_locals_below_scope(scope_depth);
                    self.unwind_finalizers(depth);
                    if !suppress_line {
                        self.set_line(*line);
                    }
                    self.emit_continue_goto(target);
                    self.end_finalizer_gaps(depth);
                    self.reachable = false;
                } else {
                    self.set_line(*line);
                }
            }
            Stmt::Throw { value, line } => {
                self.set_line(*line);
                self.emit_expr(value);
                self.pop_stack();
                self.emit_op(0xbf);
                self.reachable = false;
            }
            Stmt::Empty(line) => {
                if *line != 0 {
                    self.set_line(*line);
                }
            }
        }
    }
}
