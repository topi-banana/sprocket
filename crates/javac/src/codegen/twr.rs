use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_twr(
        &mut self,
        resources: &[sprocket_semantic::model::ResourceDecl],
        body: &Block,
        try_line: u32,
        root_multiple: bool,
    ) {
        let Some(resource) = resources.first() else {
            self.emit_block(body);
            return;
        };
        self.push_scope();
        let ty = match resource.ty.clone() {
            Some(ty) if !is_var_type(&ty) => ty,
            _ => resource
                .init
                .as_ref()
                .map(|expr| self.expr_type(expr))
                .unwrap_or(JType::Object("java/lang/Object".into())),
        };
        let Some(init) = &resource.init else {
            self.emit_block(body);
            self.pop_scope();
            return;
        };
        self.set_line(resource.line);
        self.emit_expr_as(init, &ty);
        let resource_slot = self.allocate_slot(ty.slots());
        self.emit_store(&ty, resource_slot);
        let start = self.code.len() as u32;
        self.declare_local(
            resource.name.as_deref().unwrap_or(""),
            ty.clone(),
            resource_slot,
            start,
        );
        let needs_null_check = !matches!(init, Expr::New { .. });
        let close_line = if root_multiple && body.statements.is_empty() {
            try_line
        } else {
            body.closing_line
        };
        let end_label = self.new_label();
        let start_pc = self.code.len() as u32;
        let body_entry_defined = self.defined.clone();
        self.finalizers.push(FinalizerFrame {
            gaps: Vec::new(),
            kind: FinalizerKind::TwrClose {
                ty: ty.clone(),
                slot: resource_slot,
                needs_null_check,
                line: close_line,
            },
        });
        if resources.len() > 1 {
            self.emit_twr(&resources[1..], body, try_line, root_multiple);
        } else {
            self.emit_block(body);
        }
        let end_pc = self.code.len() as u32;
        let empty_try_body = start_pc == end_pc;
        let frame_index = self.finalizers.len() - 1;
        let body_gaps = self.finalizers[frame_index].gaps.clone();
        if self.reachable {
            self.emit_finalizer_body_skip(frame_index, Some(end_label));
            if !empty_try_body && self.reachable {
                self.emit_goto_no_chain(end_label);
            }
            self.finish_finalizer_gap(frame_index);
        }
        // Current resource's own handler is outside its try body; remove frame now.
        self.finalizers.pop();
        if empty_try_body {
            self.place_label(end_label);
            self.pop_scope();
            return;
        }
        let throwable_ty = JType::Object("java/lang/Throwable".into());
        let primary_handler = self.new_label();
        let throwable_class = self.pool.class("java/lang/Throwable");
        self.place_handler_label_defined(
            primary_handler,
            alloc::vec![VType::Object("java/lang/Throwable".into())],
            body_entry_defined,
        );
        let mut startseg = start_pc;
        let mut index = 0usize;
        while index + 1 < body_gaps.len() {
            let gap_start = body_gaps[index];
            let gap_end = body_gaps[index + 1];
            if gap_start > startseg && gap_start <= end_pc {
                self.pending_handlers.push(PendingHandler {
                    start: startseg,
                    end: gap_start.min(end_pc),
                    handler: primary_handler,
                    catch_index: throwable_class,
                });
            }
            startseg = gap_end;
            index += 2;
        }
        if startseg < end_pc {
            self.pending_handlers.push(PendingHandler {
                start: startseg,
                end: end_pc,
                handler: primary_handler,
                catch_index: throwable_class,
            });
        }
        if start_pc == end_pc {
            // Keep label placed below; still generate handler body matching javac.
        }
        self.set_line(try_line);
        self.push_scope();
        let primary_slot = self.allocate_slot(1);
        self.emit_store(&throwable_ty, primary_slot);
        let start_local = self.code.len() as u32;
        self.declare_local("", throwable_ty.clone(), primary_slot, start_local);
        let rethrow_label = self.new_label();
        if needs_null_check {
            self.emit_load(&ty, resource_slot);
            self.pop_stack();
            self.emit_branch(0xc6, rethrow_label);
        }
        let close_start = self.code.len() as u32;
        let close_entry_defined = self.defined.clone();
        self.emit_resource_close(&ty, resource_slot, self.twr_close_duplicates(&ty));
        let close_end = self.code.len() as u32;
        self.emit_goto(rethrow_label);
        let suppressed_handler = self.new_label();
        self.place_handler_label_defined(
            suppressed_handler,
            alloc::vec![VType::Object("java/lang/Throwable".into())],
            close_entry_defined,
        );
        self.push_scope();
        let suppressed_slot = self.allocate_slot(1);
        self.emit_store(&throwable_ty, suppressed_slot);
        let suppressed_start = self.code.len() as u32;
        self.declare_local("", throwable_ty.clone(), suppressed_slot, suppressed_start);
        self.emit_load(&throwable_ty, primary_slot);
        self.emit_load(&throwable_ty, suppressed_slot);
        self.pop_stack();
        self.pop_stack();
        let add_suppressed = self.pool.methodref(
            "java/lang/Throwable",
            "addSuppressed",
            "(Ljava/lang/Throwable;)V",
        );
        self.emit_u2(0xb6, add_suppressed);
        self.pop_scope();
        self.place_label(rethrow_label);
        self.emit_load(&throwable_ty, primary_slot);
        self.pop_stack();
        self.emit_op(0xbf);
        self.reachable = false;
        self.pop_scope();
        self.pop_scope();
        self.pending_handlers.push(PendingHandler {
            start: close_start,
            end: close_end,
            handler: suppressed_handler,
            catch_index: throwable_class,
        });
        self.place_label(end_label);
    }
    pub(crate) fn emit_finalizer_body(&mut self, index: usize) {
        self.emit_finalizer_body_skip(index, None);
    }
    pub(crate) fn emit_finalizer_body_skip(&mut self, index: usize, skip_target: Option<usize>) {
        let start_pc = self.code.len() as u32;
        self.finalizers[index].gaps.push(start_pc);
        let kind = self.finalizers[index].kind.clone();
        let removed = self.finalizers.split_off(index);
        match &kind {
            FinalizerKind::Empty => {}
            FinalizerKind::Block(block) => {
                self.emit_block(block);
            }
            FinalizerKind::TwrClose {
                ty,
                slot,
                needs_null_check,
                line,
            } => {
                self.set_line(*line);
                if *needs_null_check {
                    let skip = skip_target.unwrap_or_else(|| self.new_label());
                    self.emit_load(ty, *slot);
                    self.pop_stack();
                    self.emit_branch(0xc6, skip);
                    self.emit_resource_close(ty, *slot, false);
                    if skip_target.is_none() {
                        self.place_label(skip);
                    }
                } else {
                    self.emit_resource_close(ty, *slot, false);
                }
            }
        }
        self.finalizers.extend(removed);
    }
    pub(crate) fn finish_finalizer_gap(&mut self, index: usize) {
        if self.finalizers[index].gaps.len() % 2 == 1 {
            let pc = self.code.len() as u32;
            self.finalizers[index].gaps.push(pc);
        }
    }
    pub(crate) fn unwind_finalizers(&mut self, target_depth: usize) {
        let len = self.finalizers.len();
        if len <= target_depth {
            return;
        }
        for index in (target_depth..len).rev() {
            self.emit_finalizer_body(index);
        }
    }
    pub(crate) fn end_finalizer_gaps(&mut self, target_depth: usize) {
        let pc = self.code.len() as u32;
        let len = self.finalizers.len();
        for index in (target_depth..len).rev() {
            if self.finalizers[index].gaps.len() % 2 == 1 {
                self.finalizers[index].gaps.push(pc);
            }
        }
    }

    fn twr_close_duplicates(&self, ty: &JType) -> bool {
        let JType::Object(name) = ty else {
            return false;
        };
        let declares_close = |owner: &str| -> bool {
            if let Some(class) = self.program.class_by_internal(owner) {
                class.methods.iter().any(|method| {
                    !method.is_constructor
                        && method.name == "close"
                        && method.descriptor == "()V"
                        && method.flags & sprocket_semantic::model::ACC_STATIC == 0
                })
            } else if sprocket_jdk::class_info(owner).is_some() {
                sprocket_jdk::methods_of(owner).any(|sig| {
                    sig.name == "close" && sig.params.is_empty() && sig.ret == "V" && !sig.is_static
                })
            } else {
                false
            }
        };
        let is_interface = |owner: &str| -> bool {
            self.program
                .class_by_internal(owner)
                .is_some_and(|class| class.flags & sprocket_semantic::model::ACC_INTERFACE != 0)
                || sprocket_jdk::is_interface(owner)
        };
        if is_interface(name) {
            if declares_close(name) {
                return false;
            }
        } else {
            let mut current = name.clone();
            let mut guard = 0;
            while !current.is_empty() && guard < 64 {
                guard += 1;
                if declares_close(&current) {
                    return false;
                }
                if let Some(class) = self.program.class_by_internal(&current) {
                    current = class.super_name.clone();
                } else if let Some(info) = sprocket_jdk::class_info(&current) {
                    current = info.super_name.to_string();
                } else {
                    break;
                }
                if current == "java/lang/Object" {
                    break;
                }
            }
        }
        let mut stack: Vec<String> = Vec::new();
        let mut visited: Vec<String> = Vec::new();
        if !is_interface(name) {
            let mut current = name.clone();
            let mut guard = 0;
            while !current.is_empty() && guard < 64 {
                guard += 1;
                if let Some(class) = self.program.class_by_internal(&current) {
                    stack.extend(class.interfaces.iter().cloned());
                    current = class.super_name.clone();
                } else if let Some(info) = sprocket_jdk::class_info(&current) {
                    stack.extend(info.interfaces.iter().map(|item| (*item).to_string()));
                    current = info.super_name.to_string();
                } else {
                    break;
                }
                if current == "java/lang/Object" {
                    break;
                }
            }
        } else {
            stack.push(name.clone());
        }
        let mut declaring: Vec<String> = Vec::new();
        while let Some(current) = stack.pop() {
            if visited.contains(&current) {
                continue;
            }
            visited.push(current.clone());
            if let Some(class) = self.program.class_by_internal(&current) {
                stack.extend(class.interfaces.iter().cloned());
            } else if let Some(info) = sprocket_jdk::class_info(&current) {
                stack.extend(info.interfaces.iter().map(|item| (*item).to_string()));
            }
            if declares_close(&current) {
                declaring.push(current);
            }
        }
        let mut maximal: Vec<String> = Vec::new();
        for candidate in &declaring {
            let overridden = declaring.iter().any(|other| {
                other != candidate
                    && self.program.is_assignable(
                        &JType::Object(other.clone()),
                        &JType::Object(candidate.clone()),
                    )
            });
            if !overridden {
                maximal.push(candidate.clone());
            }
        }
        maximal.len() > 1
    }
}
