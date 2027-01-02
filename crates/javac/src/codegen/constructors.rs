use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_constructor(&mut self) {
        let body = self.method.body.clone().unwrap_or(Block {
            statements: Vec::new(),
            line: self.method.line,
            closing_line: self.method.line,
        });
        let mut statements = body.statements.clone();
        let mut explicit_call_emitted = false;
        let call_position = statements
            .iter()
            .position(|statement| constructor_call(statement).is_some());
        if let Some(position) = call_position {
            let (is_this, args_ref, qualifier_ref) =
                constructor_call(&statements[position]).unwrap();
            let args = args_ref.to_vec();
            let qualifier = qualifier_ref.cloned();
            let call_line = first_line(&statements[position]);
            if position > 0 {
                self.emit_statements_no_scope(&statements[..position]);
            }
            if !is_this {
                self.emit_captured_prologue(body.line);
            }
            if !is_this && self.class.outer_field.is_some() {
                self.emit_outer_prologue(body.line);
            }
            // Emit explicit super(...) / this(...) at the call line.
            self.set_line(call_line);
            self.emit_op(0x2a); // aload_0
            self.push_stack(self.current_this_vtype());
            let target_owner = if is_this {
                self.class.internal_name.clone()
            } else {
                self.class.super_name.clone()
            };
            let target_outer_ty = self
                .program
                .class_by_internal(&target_owner)
                .and_then(|class| class.outer_field.as_ref().and_then(|_| class.outer.clone()));
            let enum_this_prefix =
                is_this && self.class.flags & sprocket_semantic::model::ACC_ENUM != 0;
            let mut arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
            if enum_this_prefix {
                arg_types.insert(0, JType::Int);
                arg_types.insert(0, JType::Object("java/lang/String".into()));
            }
            if let Some(outer_ty) = &target_outer_ty {
                arg_types.insert(0, JType::Object(outer_ty.clone()));
                if let Some(qualifier) = &qualifier {
                    self.emit_expr_as(qualifier, &JType::Object(outer_ty.clone()));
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
                } else if !self.emit_enclosing_instance(outer_ty) {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
            } else if let Some(qualifier) = &qualifier {
                self.emit_expr_void(qualifier);
            }
            if enum_this_prefix {
                let string_ty = JType::Object("java/lang/String".into());
                self.emit_load(&string_ty, 1);
                self.emit_load(&JType::Int, 2);
            }
            let target_caps: Vec<sprocket_semantic::model::CaptureVar> = self
                .program
                .class_by_internal(&target_owner)
                .map(|class| class.captured_vars.clone())
                .unwrap_or_default();
            for cap in &target_caps {
                arg_types.push(cap.ty.clone());
            }
            let method_info = self
                .program
                .resolve_constructor(&target_owner, &arg_types)
                .or_else(|| {
                    external_method_info(self.program, &target_owner, "<init>", &arg_types, false)
                });
            let descriptor = method_info.as_ref().map_or_else(
                || make_ctor_descriptor(&arg_types),
                |info| info.descriptor.clone(),
            );
            let user_params: Vec<JType> = method_info
                .as_ref()
                .map(|m| {
                    let start = if enum_this_prefix {
                        2
                    } else {
                        usize::from(target_outer_ty.is_some() && !m.params.is_empty())
                    };
                    let end = m.params.len().saturating_sub(target_caps.len());
                    m.params[start.min(end)..end].to_vec()
                })
                .unwrap_or_default();
            let pack_varargs = self.should_pack_varargs(method_info.as_ref(), &args, &user_params);
            self.emit_invocation_args(
                &args,
                Some(&user_params),
                pack_varargs,
                method_info
                    .as_ref()
                    .is_some_and(|info| info.varargs_generic),
                &[],
                None,
            );
            if !target_caps.is_empty() {
                let line = call_line;
                for cap in &target_caps {
                    if let Some((slot, ty)) = self.constructor_capture_param_slot(&cap.origin) {
                        self.emit_load(&ty, slot);
                    } else {
                        let value_expr = Expr::Name(cap.source.clone(), line);
                        self.emit_expr_as(&value_expr, &cap.ty);
                    }
                }
            }
            let methodref = self.pool.methodref(&target_owner, "<init>", &descriptor);
            let pop_args = descriptor_param_count(&descriptor);
            for _ in 0..=pop_args {
                self.pop_stack();
            }
            self.emit_u2(0xb7, methodref);
            self.this_initialized = true;
            self.this_init_pc = Some(self.code.len() as u32);
            explicit_call_emitted = true;
            let remaining = statements[position + 1..].to_vec();
            if is_this {
                // this(...) replaces field initialization.
                self.emit_constructor_body(&remaining, body.closing_line);
                return;
            }
            statements = remaining;
        }
        if !explicit_call_emitted {
            self.emit_captured_prologue(body.line);
            if self.class.outer_field.is_some() {
                self.emit_outer_prologue(body.line);
            }
            self.set_line(body.line);
            if self.class.flags & sprocket_semantic::model::ACC_ENUM != 0 {
                self.emit_op(0x2a); // aload_0
                self.push_stack(self.current_this_vtype());
                let string_ty = JType::Object("java/lang/String".into());
                self.emit_load(&string_ty, 1);
                self.emit_load(&JType::Int, 2);
                let methodref =
                    self.pool
                        .methodref("java/lang/Enum", "<init>", "(Ljava/lang/String;I)V");
                self.pop_stack();
                self.pop_stack();
                self.pop_stack();
                self.emit_u2(0xb7, methodref);
            } else {
                self.emit_op(0x2a); // aload_0
                self.push_stack(self.current_this_vtype());
                let super_class = self
                    .program
                    .class_by_internal(&self.class.super_name)
                    .cloned();
                let super_outer_ty = super_class
                    .as_ref()
                    .and_then(|class| class.outer_field.as_ref().and_then(|_| class.outer.clone()));
                let super_caps: Vec<sprocket_semantic::model::CaptureVar> = super_class
                    .as_ref()
                    .map(|class| class.captured_vars.clone())
                    .unwrap_or_default();
                let mut super_arg_types: Vec<JType> = Vec::new();
                if let Some(super_outer) = super_outer_ty {
                    super_arg_types.push(JType::Object(super_outer.clone()));
                    if !self.emit_enclosing_instance(&super_outer) {
                        self.emit_op(0x2a);
                        self.push_stack(self.current_this_vtype());
                    }
                }
                self.emit_arguments(&[], None);
                if !super_caps.is_empty() {
                    for cap in &super_caps {
                        super_arg_types.push(cap.ty.clone());
                        if let Some((slot, ty)) = self.constructor_capture_param_slot(&cap.origin) {
                            self.emit_load(&ty, slot);
                        } else {
                            let value_expr = Expr::Name(cap.source.clone(), body.line);
                            self.emit_expr_as(&value_expr, &cap.ty);
                        }
                    }
                }
                let descriptor = self
                    .program
                    .resolve_constructor(&self.class.super_name, &super_arg_types)
                    .map_or_else(
                        || {
                            let mut desc = String::from("(");
                            for ty in &super_arg_types {
                                desc.push_str(&ty.descriptor());
                            }
                            desc.push_str(")V");
                            desc
                        },
                        |info| info.descriptor,
                    );
                let methodref = self
                    .pool
                    .methodref(&self.class.super_name, "<init>", &descriptor);
                for _ in 0..=super_arg_types.len() {
                    self.pop_stack();
                }
                self.emit_u2(0xb7, methodref);
            }
            self.this_initialized = true;
            self.this_init_pc = Some(self.code.len() as u32);
        }
        // Instance field initializers and initializer blocks are not in the
        // constructor parameter scope.
        let previous_floor = self.local_visibility_floor;
        self.local_visibility_floor = self.locals.len();
        self.in_instance_init = true;
        for item in &self.class.instance_init {
            self.emit_init_item(item, false);
        }
        self.in_instance_init = false;
        self.local_visibility_floor = previous_floor;
        self.emit_constructor_body(&statements, body.closing_line);
    }
    pub(crate) fn emit_constructor_body(&mut self, statements: &[Stmt], closing_line: u32) {
        self.emit_statements_no_scope(statements);
        if self.reachable {
            self.set_line(closing_line);
            self.emit_op(0xb1);
            self.reachable = false;
        }
    }
}
