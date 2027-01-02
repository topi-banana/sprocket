use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_switch_stmt(
        &mut self,
        selector: &Expr,
        cases: &[SwitchCaseDecl],
        line: &u32,
    ) {
        let selector_ty_early = self.expr_type(selector);
        let has_null_label = cases.iter().any(|case| {
            case.labels
                .iter()
                .flatten()
                .any(|label| matches!(label, Expr::NullLit(_)))
        });
        if has_null_label && selector_ty_early.is_reference() {
            self.emit_pattern_switch(selector, cases, *line, &selector_ty_early);
            return;
        }
        if is_string(&selector_ty_early) {
            self.emit_string_switch(selector, cases, *line);
            return;
        }
        let case_labels: Vec<usize> = (0..cases.len()).map(|_| self.new_label()).collect();
        let end = self.new_label();
        let default_case = cases
            .iter()
            .position(|case| case.labels.iter().any(Option::is_none));
        let default_label = default_case.map_or(end, |index| case_labels[index]);
        let mut keyed: Vec<(i64, usize)> = Vec::new();
        let selector_ty = selector_ty_early;
        let enum_info = match &selector_ty {
            JType::Object(name) if self.program.is_enum_type(name) => Some(name.clone()),
            _ => None,
        };
        let mut compile_time_enum = false;
        let mut runtime_map: Option<(String, String)> = None;
        let mut compiled_enum_values: Option<Vec<String>> = None;
        if let Some(enum_name) = &enum_info {
            let source_enum = self
                .program
                .class_by_internal(enum_name)
                .filter(|class| class.flags & sprocket_semantic::model::ACC_ENUM != 0);
            compile_time_enum = source_enum.is_some()
                && self.program.top_root(enum_name)
                    == self.program.top_root(&self.class.internal_name);
            if compile_time_enum {
                compiled_enum_values = Some(
                    source_enum
                        .map(|class| {
                            class
                                .enum_constants
                                .iter()
                                .map(|constant| constant.name.clone())
                                .collect()
                        })
                        .unwrap_or_default(),
                );
            } else {
                runtime_map = Some(self.program.enum_switch_for(
                    &self.class.internal_name,
                    enum_name,
                    *line,
                ));
            }
            for (index, case) in cases.iter().enumerate() {
                for label in case.labels.iter().flatten() {
                    let Some(constant) = enum_case_constant_name(label) else {
                        continue;
                    };
                    let value = if compile_time_enum {
                        compiled_enum_values
                            .as_ref()
                            .and_then(|names| names.iter().position(|name| name == &constant))
                            .map_or(0, |value| value as i64)
                    } else {
                        i64::from(self.program.enum_switch_case_value(
                            &self.class.internal_name,
                            enum_name,
                            &constant,
                        ))
                    };
                    keyed.push((value, index));
                }
            }
        } else {
            for (index, case) in cases.iter().enumerate() {
                for label in case.labels.iter().flatten() {
                    if let Some(value) = self.eval_const_int(label) {
                        keyed.push((value, index));
                    }
                }
            }
        }
        self.set_line(*line);
        if let Some(enum_name) = &enum_info {
            if compile_time_enum {
                self.emit_expr_typed(selector);
                let ordinal = self.pool.methodref(enum_name, "ordinal", "()I");
                self.pop_stack();
                self.emit_u2(0xb6, ordinal);
                self.push_stack(VType::Int);
                self.pop_stack();
            } else {
                let (helper, field_name) = runtime_map.as_ref().unwrap();
                let field = self.pool.fieldref(helper, field_name, "[I");
                self.emit_u2(0xb2, field);
                self.push_stack(VType::Object("[I".into()));
                self.emit_expr_typed(selector);
                let ordinal = self.pool.methodref(enum_name, "ordinal", "()I");
                self.pop_stack();
                self.emit_u2(0xb6, ordinal);
                self.push_stack(VType::Int);
                self.pop_stack();
                self.pop_stack();
                self.emit_op(0x2e);
                self.push_stack(VType::Int);
                self.pop_stack();
            }
        } else {
            self.emit_expr_as(selector, &JType::Int);
            self.pop_stack();
        }
        if cases.is_empty() {
            self.emit_op(0x57);
        }
        if !cases.is_empty() {
            for &label in &case_labels {
                self.reference_label(label, Vec::new());
            }
            if default_case.is_none() {
                self.reference_label(end, Vec::new());
            }
            self.emit_switch_instruction(&keyed, &case_labels, default_label);
        }
        let scope_depth = self.scopes.len();
        self.push_scope();
        self.loops.push(LoopContext {
            break_label: end,
            continue_label: None,
            finalizer_depth: self.finalizers.len(),
            scope_depth,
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
        self.pop_scope();
        self.place_label(end);
    }
}
