use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_clinit(&mut self) {
        if self.class.has_assertions {
            if self.class.flags & sprocket_semantic::model::ACC_INTERFACE != 0 {
                if let Some(owner) = self.class.assertions_disabled_owner.clone() {
                    self.set_line(self.class.start_line);
                    let field = self.pool.fieldref(&owner, "$assertionsDisabled", "Z");
                    self.emit_u2(0xb2, field);
                    self.push_stack(VType::Int);
                    self.pop_stack();
                    let end_label = self.new_label();
                    self.emit_branch(0x99, end_label);
                    self.place_label(end_label);
                }
            } else {
                self.set_line(self.class.start_line);
                let status_class = self
                    .class
                    .assertions_status_class
                    .clone()
                    .unwrap_or_else(|| self.program.top_root(&self.class.internal_name));
                let class_index = self.pool.class(&status_class);
                self.emit_ldc(class_index);
                self.push_stack(VType::Object("java/lang/Class".into()));
                let desired =
                    self.pool
                        .methodref("java/lang/Class", "desiredAssertionStatus", "()Z");
                self.pop_stack();
                self.emit_u2(0xb6, desired);
                self.push_stack(VType::Int);
                self.pop_stack();
                let false_label = self.new_label();
                let put_label = self.new_label();
                self.emit_branch(0x9a, false_label);
                self.emit_op(0x04);
                self.push_stack(VType::Int);
                self.emit_goto(put_label);
                self.place_label(false_label);
                self.emit_op(0x03);
                self.push_stack(VType::Int);
                self.place_label(put_label);
                let field =
                    self.pool
                        .fieldref(&self.class.internal_name, "$assertionsDisabled", "Z");
                self.pop_stack();
                self.emit_u2(0xb3, field);
            }
        }
        let is_enum = self.class.flags & sprocket_semantic::model::ACC_ENUM != 0;
        if is_enum {
            let class_name = self.class.internal_name.clone();
            let enum_ty = JType::Object(class_name.clone());
            let string_ty = JType::Object("java/lang/String".into());
            let constants = self.class.enum_constants.clone();
            for (ordinal, constant) in constants.iter().enumerate() {
                self.set_line(constant.line);
                let class_index = self.pool.class(&class_name);
                self.emit_u2(0xbb, class_index);
                self.push_stack(VType::Object(class_name.clone()));
                self.emit_op(0x59);
                self.push_stack(VType::Object(class_name.clone()));
                let name_index = self.pool.string(&constant.name);
                self.emit_ldc(name_index);
                self.push_stack(VType::Object("java/lang/String".into()));
                self.emit_int(ordinal as i32);
                let mut arg_types = alloc::vec![string_ty.clone(), JType::Int];
                arg_types.extend(constant.args.iter().map(|arg| self.expr_type(arg)));
                let ctor = self.program.resolve_constructor(&class_name, &arg_types);
                let descriptor = ctor.as_ref().map_or_else(
                    || make_ctor_descriptor(&arg_types),
                    |info| info.descriptor.clone(),
                );
                let enum_caps = self
                    .program
                    .class_by_internal(&class_name)
                    .map_or(0, |class| class.captured_vars.len());
                let user_params: Vec<JType> = ctor
                    .as_ref()
                    .map(|info| {
                        let start = 2.min(info.params.len());
                        let end = info.params.len().saturating_sub(enum_caps);
                        info.params[start.min(end)..end].to_vec()
                    })
                    .unwrap_or_default();
                let pack_varargs =
                    self.should_pack_varargs(ctor.as_ref(), &constant.args, &user_params);
                self.emit_invocation_args(
                    &constant.args,
                    Some(&user_params),
                    pack_varargs,
                    ctor.as_ref().is_some_and(|info| info.varargs_generic),
                    &[],
                    None,
                );
                let methodref = self.pool.methodref(&class_name, "<init>", &descriptor);
                let pop_args = descriptor_param_count(&descriptor);
                for _ in 0..=pop_args {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Object(class_name.clone());
                }
                let field_descriptor = format!("L{class_name};");
                let field = self
                    .pool
                    .fieldref(&class_name, &constant.name, &field_descriptor);
                self.pop_stack();
                self.emit_u2(0xb3, field);
            }
            let _ = enum_ty;
            let class_name = self.class.internal_name.clone();
            let array_descriptor = format!("[L{class_name};");
            self.set_line(self.class.start_line);
            let values =
                self.pool
                    .methodref(&class_name, "$values", &format!("(){array_descriptor}"));
            self.emit_u2(0xb8, values);
            self.push_stack(VType::Object(array_descriptor.clone()));
            let field = self.pool.fieldref(
                &class_name,
                &self.enum_values_field_name(),
                &array_descriptor,
            );
            self.pop_stack();
            self.emit_u2(0xb3, field);
        }
        for item in &self.class.static_init {
            self.emit_init_item(item, true);
        }
        if self.reachable {
            let end_line = self
                .class
                .static_init
                .last()
                .map_or(self.class.start_line, |item| match item {
                    InitItem::Field { line, .. } => *line,
                    InitItem::Block(block) => block.closing_line,
                });
            self.set_line(end_line);
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }
    pub(crate) fn emit_init_item(&mut self, item: &InitItem, is_static: bool) {
        self.call_generic_cache.borrow_mut().clear();
        self.resolve_call_cache.borrow_mut().clear();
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
                    self.push_stack(self.current_this_vtype());
                }
                let receiver_gtype = if is_static {
                    GType::object(&self.class.internal_name)
                } else {
                    self.self_gtype()
                };
                let field_gtype = self.field_gtype_from(
                    &self.class.internal_name,
                    name,
                    ty,
                    Some(&receiver_gtype),
                );
                let saved_expected = self.expected_gtype.clone();
                if matches!(expr, Expr::Call { .. }) {
                    self.expected_gtype = Some(field_gtype);
                }
                self.emit_expr_as(expr, ty);
                self.expected_gtype = saved_expected;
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
}
