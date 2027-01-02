use super::*;
use sprocket_semantic::model::{CatchClause, ResourceDecl};

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_try_stmt(
        &mut self,
        resources: &[ResourceDecl],
        body: &Block,
        catches: &[CatchClause],
        finally: &Option<Block>,
        end_line: &u32,
        line: &u32,
    ) {
        if !resources.is_empty() && catches.is_empty() && finally.is_none() {
            self.emit_twr(resources, body, *line, resources.len() > 1);
            return;
        }
        if resources.is_empty() {
            let has_body = !body.statements.is_empty();
            let has_catchers = !catches.is_empty();
            let has_finally = finally
                .as_ref()
                .is_some_and(|block| !block.statements.is_empty());
            if !has_catchers && !has_finally {
                self.emit_block(body);
                return;
            }
            if !has_body {
                if has_finally {
                    if let Some(finally_block) = finally {
                        self.emit_block(finally_block);
                    }
                } else {
                    self.emit_block(body);
                }
                return;
            }
        }
        let start_pc = self.code.len() as u32;
        let try_entry_defined = self.defined.clone();
        let throwable_ty = JType::Object("java/lang/Throwable".into());
        let end_label = self.new_label();
        self.finalizers.push(FinalizerFrame {
            gaps: Vec::new(),
            kind: match finally {
                Some(finally) => FinalizerKind::Block(finally.clone()),
                None => FinalizerKind::Empty,
            },
        });
        if !resources.is_empty() {
            self.emit_twr(resources, body, *line, resources.len() > 1);
        } else {
            self.emit_block(body);
        }
        let end_pc = self.code.len() as u32;
        let body_gaps = self
            .finalizers
            .last()
            .map_or_else(Vec::new, |frame| frame.gaps.clone());
        if self.reachable {
            let index = self.finalizers.len() - 1;
            if finally.is_some() {
                self.emit_finalizer_body(index);
            } else {
                self.finalizers[index].gaps.push(self.code.len() as u32);
            }
            if self.reachable {
                if finally.is_some() {
                    if self.suppress_next_line {
                        self.suppress_next_line = false;
                    } else {
                        self.set_line(*end_line);
                    }
                    self.emit_goto_try_exit(end_label);
                } else {
                    self.set_line(*end_line);
                    self.emit_goto_no_chain(end_label);
                }
            }
            self.finish_finalizer_gap(index);
        }
        for (catch_position, clause) in catches.iter().enumerate() {
            let handler_label = self.new_label();
            let effective_ty = self.common_supertype_of(&clause.types);
            let handler_ty = match &effective_ty {
                JType::Object(name) => name.clone(),
                _ => "java/lang/Throwable".into(),
            };
            let catch_indices: Vec<u16> = clause
                .types
                .iter()
                .map(|ty| match ty {
                    JType::Object(name) => self.pool.class(name.as_str()),
                    other => self.pool.class(&other.descriptor()),
                })
                .collect();
            self.place_handler_label_defined(
                handler_label,
                alloc::vec![VType::Object(handler_ty.clone())],
                try_entry_defined.clone(),
            );
            self.push_split_handlers_multi(
                start_pc,
                end_pc,
                &body_gaps,
                handler_label,
                &catch_indices,
            );
            self.set_line(clause.line);
            self.push_scope();
            let slot = self.allocate_slot(effective_ty.slots());
            self.emit_store(&effective_ty, slot);
            let start_local = self.code.len() as u32;
            self.declare_local(&clause.name, effective_ty.clone(), slot, start_local);
            self.emit_block(&clause.body);
            self.pop_scope();
            if finally.is_some() {
                if self.reachable {
                    let index = self.finalizers.len() - 1;
                    self.emit_finalizer_body(index);
                    if self.reachable {
                        self.set_line(*end_line);
                        self.emit_goto(end_label);
                    }
                    self.finish_finalizer_gap(index);
                }
            } else if self.reachable && catch_position + 1 < catches.len() {
                self.set_line(*end_line);
                self.emit_goto(end_label);
            }
        }
        let has_finally = finally.is_some();
        if let Some(finally_block) = finally {
            if start_pc != end_pc {
                let index = self.finalizers.len() - 1;
                let finally_handler = self.new_label();
                self.place_handler_label_defined(
                    finally_handler,
                    alloc::vec![VType::Object("java/lang/Throwable".into())],
                    try_entry_defined.clone(),
                );
                let gaps = self.finalizers[index].gaps.clone();
                let mut startseg = start_pc;
                let mut gap_index = 0usize;
                while gap_index + 1 < gaps.len() {
                    let gap_start = gaps[gap_index];
                    let gap_end = gaps[gap_index + 1];
                    if startseg < gap_start {
                        self.pending_handlers.push(PendingHandler {
                            start: startseg,
                            end: gap_start,
                            handler: finally_handler,
                            catch_index: 0,
                        });
                    }
                    startseg = gap_end;
                    gap_index += 2;
                }
                if gap_index < gaps.len() {
                    let gap_start = gaps[gap_index];
                    if startseg < gap_start {
                        self.pending_handlers.push(PendingHandler {
                            start: startseg,
                            end: gap_start,
                            handler: finally_handler,
                            catch_index: 0,
                        });
                    }
                }
                self.set_line(block_first_line(finally_block));
                self.push_scope();
                let previous_slot_floor = self.slot_floor;
                self.slot_floor = self.max_locals;
                let slot = self.allocate_fresh_slot(1);
                self.emit_store(&throwable_ty, slot);
                let start_local = self.code.len() as u32;
                self.declare_local("", throwable_ty.clone(), slot, start_local);
                self.emit_finalizer_body(index);
                let after_gaps = self.finalizers[index].gaps.clone();
                if after_gaps.len() > gaps.len() {
                    let gap_start = after_gaps[gaps.len()];
                    if startseg < gap_start {
                        self.pending_handlers.push(PendingHandler {
                            start: startseg,
                            end: gap_start,
                            handler: finally_handler,
                            catch_index: 0,
                        });
                    }
                }
                if self.reachable {
                    self.set_line(finally_block.closing_line);
                    self.emit_load(&throwable_ty, slot);
                    self.pop_stack();
                    self.emit_op(0xbf);
                }
                self.reachable = false;
                self.pop_scope();
                self.slot_floor = previous_slot_floor;
            }
        }
        if has_finally || !has_finally {
            self.finalizers.pop();
        }
        self.set_line(*end_line);
        self.place_label(end_label);
    }
}
