use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_string_switch(
        &mut self,
        selector: &Expr,
        cases: &[SwitchCaseDecl],
        line: u32,
    ) {
        if cases.is_empty() {
            self.set_line(line);
            self.emit_expr(selector);
            self.emit_op(0x59);
            if let Some(top) = self.stack.last() {
                self.push_stack(top.clone());
            }
            let require = self.pool.methodref(
                "java/util/Objects",
                "requireNonNull",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
            );
            self.pop_stack();
            self.emit_u2(0xb8, require);
            self.push_stack(VType::Object("java/lang/Object".into()));
            self.pop_stack();
            self.emit_op(0x57);
            self.emit_op(0x57);
            self.pop_stack();
            return;
        }
        let switch_line = line;
        let mut hash_groups: Vec<(i32, Vec<String>)> = Vec::new();
        let mut label_positions: Vec<(String, i32)> = Vec::new();
        let mut null_case_label: Option<i32> = None;
        let mut second_cases: Vec<SwitchCaseDecl> = Vec::new();
        for (case_position, case) in cases.iter().enumerate() {
            let case_position = case_position as i32;
            let mut labels = Vec::new();
            let mut string_labels = Vec::new();
            for label in &case.labels {
                match label {
                    None => labels.push(None),
                    Some(Expr::NullLit(_)) => {
                        null_case_label = Some(case_position);
                        labels.push(Some(Expr::IntLit(case_position, switch_line)));
                    }
                    Some(expr) => {
                        if let Some(text) = self.eval_const_string(expr) {
                            string_labels.push(text);
                            labels.push(Some(Expr::IntLit(case_position, switch_line)));
                        } else {
                            labels.push(None);
                        }
                    }
                }
            }
            for text in string_labels {
                if !label_positions
                    .iter()
                    .any(|(existing, _)| existing == &text)
                {
                    label_positions.push((text.clone(), case_position));
                }
                let hash = java_string_hash(&text);
                if let Some((_, group)) = hash_groups.iter_mut().find(|(h, _)| *h == hash) {
                    if !group.contains(&text) {
                        group.push(text.clone());
                    }
                } else {
                    hash_groups.push((hash, alloc::vec![text.clone()]));
                }
            }
            if labels.is_empty() {
                labels.push(None);
            }
            second_cases.push(SwitchCaseDecl {
                labels,
                statements: case.statements.clone(),
                is_arrow: case.is_arrow,
            });
        }
        let _ = null_case_label;
        self.push_scope();
        let string_ty = JType::Object("java/lang/String".into());
        let mut s_name = "$s$switch".to_string();
        while self.active_local(&s_name).is_some() {
            s_name.push('$');
        }
        let mut tmp_name = "$tmp$switch".to_string();
        while self.active_local(&tmp_name).is_some() {
            tmp_name.push('$');
        }
        let s_slot = self.allocate_slot(1);
        self.set_line(switch_line);
        self.emit_expr_as(selector, &string_ty);
        self.emit_store(&string_ty, s_slot);
        let start = self.code.len() as u32;
        self.declare_local(&s_name, string_ty.clone(), s_slot, start);
        let tmp_slot = self.allocate_slot(1);
        self.emit_int(-1);
        self.emit_store(&JType::Int, tmp_slot);
        let start = self.code.len() as u32;
        self.declare_local(&tmp_name, JType::Int, tmp_slot, start);
        let end_first = self.new_label();
        let group_labels: Vec<usize> = (0..hash_groups.len()).map(|_| self.new_label()).collect();
        if hash_groups.is_empty() {
            self.set_line(switch_line);
            self.emit_load(&string_ty, s_slot);
            self.pop_stack();
            let hash = self.pool.methodref("java/lang/String", "hashCode", "()I");
            self.emit_u2(0xb6, hash);
            self.push_stack(VType::Int);
            self.pop_stack();
            self.emit_op(0x57);
        } else {
            self.set_line(switch_line);
            self.emit_load(&string_ty, s_slot);
            self.pop_stack();
            let hash = self.pool.methodref("java/lang/String", "hashCode", "()I");
            self.emit_u2(0xb6, hash);
            self.push_stack(VType::Int);
            self.pop_stack();
            let keyed: Vec<(i64, usize)> = hash_groups
                .iter()
                .enumerate()
                .map(|(index, (hash, _))| (i64::from(*hash), index))
                .collect();
            for &label in &group_labels {
                self.reference_label(label, Vec::new());
            }
            self.reference_label(end_first, Vec::new());
            self.emit_switch_instruction(&keyed, &group_labels, end_first);
            let group_count = hash_groups.len();
            for (group_index, (_, strings)) in hash_groups.iter().enumerate() {
                self.place_label(group_labels[group_index]);
                let is_last_group = group_index + 1 == group_count;
                let string_count = strings.len();
                for (index, text) in strings.iter().enumerate() {
                    let is_last_string = index + 1 == string_count;
                    let next_label = if is_last_string {
                        None
                    } else {
                        Some(self.new_label())
                    };
                    self.emit_load(&string_ty, s_slot);
                    let string_index = self.pool.string(text);
                    self.emit_ldc(string_index);
                    self.push_stack(VType::Object("java/lang/String".into()));
                    let equals =
                        self.pool
                            .methodref("java/lang/String", "equals", "(Ljava/lang/Object;)Z");
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_u2(0xb6, equals);
                    self.push_stack(VType::Int);
                    self.pop_stack();
                    let false_target = next_label.unwrap_or(end_first);
                    self.emit_branch(0x99, false_target);
                    let pos = label_positions
                        .iter()
                        .find(|(name, _)| name == text)
                        .map_or(0, |(_, pos)| *pos);
                    self.emit_int(pos);
                    self.emit_store(&JType::Int, tmp_slot);
                    if !is_last_string {
                        self.emit_goto(end_first);
                        self.place_label(next_label.unwrap());
                    }
                }
                if !is_last_group {
                    self.emit_goto(end_first);
                }
            }
            self.place_label(end_first);
        }
        let trivial_default_only = hash_groups.is_empty()
            && second_cases.len() == 1
            && second_cases[0].labels.iter().all(Option::is_none)
            && second_cases[0]
                .statements
                .iter()
                .all(|statement| matches!(statement, Stmt::Break { .. } | Stmt::Empty(_)));
        let synthetic_selector = Expr::Name(tmp_name, switch_line);
        let synthetic = Stmt::Switch {
            selector: synthetic_selector,
            cases: second_cases,
            line: switch_line,
        };
        self.emit_stmt(&synthetic);
        let end_pc = self.code.len() as u32;
        self.pop_scope();
        if trivial_default_only {
            for local in &mut self.locals {
                if (local.slot == s_slot || local.slot == tmp_slot) && local.end == Some(end_pc) {
                    local.end = Some(end_pc + 1);
                }
            }
        }
    }
}
