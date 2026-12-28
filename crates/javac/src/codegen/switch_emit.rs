use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_switch_instruction(
        &mut self,
        keyed: &[(i64, usize)],
        case_labels: &[usize],
        default_label: usize,
    ) {
        let mut keyed: Vec<(i64, usize)> = keyed.to_vec();
        keyed.sort_by_key(|(value, _)| *value);
        keyed.dedup_by_key(|(value, _)| *value);
        let min_key = keyed.first().map_or(0, |(value, _)| *value);
        let max_key = keyed.last().map_or(0, |(value, _)| *value);
        let span = max_key - min_key + 1;
        let nlabels = keyed.len() as i64;
        let table_space = 4_i64.saturating_add(span);
        let lookup_space = 3_i64.saturating_add(2 * nlabels);
        let use_table = nlabels > 0
            && table_space.saturating_add(9) <= lookup_space.saturating_add(3 * nlabels);
        self.flush_line();
        let switch_pc = self.code.len() as u32;
        let opcode = if use_table { 0xaa } else { 0xab };
        self.code.push(opcode);
        while self.code.len() % 4 != 0 {
            self.code.push(0);
        }
        self.code.extend_from_slice(&[0, 0, 0, 0]);
        let default_position = self.code.len() - 4;
        self.switch_fixups.push(SwitchFixup {
            position: default_position,
            switch_pc,
            label: default_label,
        });
        if use_table {
            self.code.extend_from_slice(&(min_key as i32).to_be_bytes());
            self.code.extend_from_slice(&(max_key as i32).to_be_bytes());
            for value in min_key..=max_key {
                let target = keyed
                    .iter()
                    .find(|(key, _)| *key == value)
                    .map_or(default_label, |(_, index)| case_labels[*index]);
                let position = self.code.len();
                self.code.extend_from_slice(&[0, 0, 0, 0]);
                self.switch_fixups.push(SwitchFixup {
                    position,
                    switch_pc,
                    label: target,
                });
            }
        } else {
            self.code
                .extend_from_slice(&(keyed.len() as i32).to_be_bytes());
            for (value, index) in &keyed {
                self.code.extend_from_slice(&(*value as i32).to_be_bytes());
                let position = self.code.len();
                self.code.extend_from_slice(&[0, 0, 0, 0]);
                self.switch_fixups.push(SwitchFixup {
                    position,
                    switch_pc,
                    label: case_labels[*index],
                });
            }
        }
    }
    pub(crate) fn type_switch_bootstrap(&mut self, args: alloc::vec::Vec<String>) -> u16 {
        let bootstrap = BootstrapMethod::TypeSwitch { args };
        if let Some(index) = self
            .bootstraps
            .iter()
            .position(|existing| existing == &bootstrap)
        {
            index as u16
        } else {
            let index = self.bootstraps.len() as u16;
            self.bootstraps.push(bootstrap);
            index
        }
    }
    pub(crate) fn emit_pattern_switch(
        &mut self,
        selector: &Expr,
        cases: &[SwitchCaseDecl],
        line: u32,
        selector_ty: &JType,
    ) {
        self.push_scope();
        let selector_slot = self.allocate_slot(selector_ty.slots());
        let start = self.code.len() as u32;
        self.declare_local("", selector_ty.clone(), selector_slot, start);
        self.set_line(line);
        self.emit_expr_as(selector, selector_ty);
        self.emit_store(selector_ty, selector_slot);
        let index_slot = self.allocate_slot(1);
        let start = self.code.len() as u32;
        self.declare_local("", JType::Int, index_slot, start);
        self.emit_int(0);
        self.emit_store(&JType::Int, index_slot);

        let case_labels: Vec<usize> = (0..cases.len()).map(|_| self.new_label()).collect();
        let end = self.new_label();
        let default_case = cases
            .iter()
            .position(|case| case.labels.iter().any(Option::is_none));
        let default_label = default_case.map_or(end, |index| case_labels[index]);
        let mut keyed: Vec<(i64, usize)> = Vec::new();
        let mut bootstrap_args: Vec<String> = Vec::new();
        let mut next_label = 0i64;
        for (case_index, case) in cases.iter().enumerate() {
            for label in case.labels.iter().flatten() {
                match label {
                    Expr::NullLit(_) => keyed.push((-1, case_index)),
                    _ => {
                        if let Some(text) = self.eval_const_string(label) {
                            keyed.push((next_label, case_index));
                            bootstrap_args.push(text);
                            next_label += 1;
                        } else if let Some(value) = self.eval_const_int(label) {
                            keyed.push((value, case_index));
                        }
                    }
                }
            }
        }
        let bootstrap_index = self.type_switch_bootstrap(bootstrap_args);
        let descriptor = alloc::format!("({}I)I", selector_ty.descriptor());
        let indy = self
            .pool
            .invoke_dynamic(bootstrap_index, "typeSwitch", &descriptor);
        let selector_frame_label = self.new_label();
        self.place_label(selector_frame_label);
        self.mark_frame_needed(selector_frame_label);
        self.emit_load(selector_ty, selector_slot);
        self.emit_load(&JType::Int, index_slot);
        self.pop_stack();
        self.pop_stack();
        self.set_line(line);
        self.emit_u2(0xba, indy);
        self.code.extend_from_slice(&[0, 0]);
        self.push_stack(VType::Int);
        self.pop_stack();
        if !cases.is_empty() {
            for &label in &case_labels {
                self.reference_label(label, Vec::new());
            }
            if default_case.is_none() {
                self.reference_label(end, Vec::new());
            }
            self.emit_switch_instruction(&keyed, &case_labels, default_label);
        }
        self.loops.push(LoopContext {
            break_label: end,
            continue_label: None,
            finalizer_depth: self.finalizers.len(),
            scope_depth: self.scopes.len(),
            is_switch: true,
        });
        for (index, case) in cases.iter().enumerate() {
            self.place_label(case_labels[index]);
            let is_last_case = index + 1 == cases.len();
            let statement_count = case.statements.len();
            for (position, statement) in case.statements.iter().enumerate() {
                if !self.reachable {
                    if let Stmt::LocalVar {
                        ty,
                        declarations,
                        flags,
                        ..
                    } = statement
                    {
                        self.declare_unreachable_local(ty, declarations, flags);
                    }
                    continue;
                }
                let trailing_break = is_last_case
                    && position + 1 == statement_count
                    && matches!(statement, Stmt::Break { .. });
                if trailing_break {
                    self.reference_label(end, Vec::new());
                    self.reachable = false;
                    continue;
                }
                self.emit_stmt(statement);
            }
            if case.is_arrow && !is_last_case && self.reachable {
                self.emit_goto(end);
                self.reachable = false;
            }
        }
        self.loops.pop();
        self.place_label(end);
        self.pop_scope();
    }
}
