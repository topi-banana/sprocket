use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_new_expr(
        &mut self,
        expr: &Expr,
        receiver: &Option<Box<Expr>>,
        type_name: &str,
        args: &[Expr],
    ) -> JType {
        let effective_type = if let Some(receiver) = receiver {
            let receiver_class = match self.expr_type(receiver) {
                JType::Object(name) => Some(name),
                _ => None,
            };
            if let Some(receiver_class) = receiver_class {
                let simple = type_name
                    .rsplit(['$', '/', '.'])
                    .next()
                    .unwrap_or(type_name);
                let candidate = format!("{receiver_class}${simple}");
                if self.program.class_by_internal(&candidate).is_some() {
                    candidate
                } else {
                    type_name.to_string()
                }
            } else {
                type_name.to_string()
            }
        } else {
            type_name.to_string()
        };
        let type_name = &effective_type;
        let target_outer = self
            .program
            .class_by_internal(type_name)
            .and_then(|class| class.outer_field.as_ref().map(|_| class.outer.clone()))
            .flatten();
        let captured: Vec<sprocket_semantic::model::CaptureVar> = self
            .program
            .class_by_internal(type_name)
            .map(|class| class.captured_vars.clone())
            .unwrap_or_default();
        let mut arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
        if let Some(outer) = &target_outer {
            arg_types.insert(0, JType::Object(outer.clone()));
        }
        for cap in &captured {
            arg_types.push(cap.ty.clone());
        }
        let class_index = self.pool.class(type_name);
        let new_pc = self.code.len() as u32;
        let uninit = VType::Uninitialized(new_pc as u16);
        self.emit_u2(0xbb, class_index);
        self.push_stack(uninit.clone());
        self.emit_op(0x59);
        self.push_stack(uninit);
        if let Some(outer) = &target_outer {
            if let Some(receiver) = receiver {
                let skip_null_check = matches!(receiver.as_ref(), Expr::New { .. });
                self.emit_expr_as(receiver, &JType::Object(outer.clone()));
                if !skip_null_check {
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
                }
            } else {
                let target_is_local = self
                    .program
                    .class_by_internal(type_name)
                    .is_some_and(|class| class.is_local);
                let use_this = !target_is_local
                    && self.method.flags & ACC_STATIC == 0
                    && !(self.method.is_constructor && !self.this_initialized)
                    && self.program.is_assignable(
                        &JType::Object(self.class.internal_name.clone()),
                        &JType::Object(outer.clone()),
                    );
                if use_this {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                } else if !self.emit_enclosing_instance(outer) {
                    self.emit_int(0);
                    self.pop_stack();
                    self.emit_op(0x01);
                    self.push_stack(VType::Null);
                }
            }
        }
        let ctor = self
            .program
            .resolve_constructor(type_name, &arg_types)
            .or_else(|| external_method_info(self.program, type_name, "<init>", &arg_types, false));
        let descriptor = ctor.as_ref().map_or_else(
            || make_ctor_descriptor(&arg_types),
            |info| info.descriptor.clone(),
        );
        let user_params: Vec<JType> = ctor
            .as_ref()
            .map(|m| {
                let start = usize::from(target_outer.is_some() && !m.params.is_empty());
                let end = m.params.len().saturating_sub(captured.len());
                m.params[start.min(end)..end].to_vec()
            })
            .unwrap_or_default();
        let pack_varargs = self.should_pack_varargs(ctor.as_ref(), args, &user_params);
        self.emit_invocation_args(
            args,
            Some(&user_params),
            pack_varargs,
            ctor.as_ref().is_some_and(|info| info.varargs_generic),
            &[],
            None,
        );
        if !captured.is_empty() {
            let line = expr.line();
            for cap in &captured {
                let value_expr = Expr::Name(cap.source.clone(), line);
                self.emit_expr_as(&value_expr, &cap.ty);
            }
        }
        let methodref = self.pool.methodref(type_name, "<init>", &descriptor);
        let pop_args = descriptor_param_count(&descriptor);
        for _ in 0..=pop_args {
            self.pop_stack();
        }
        self.emit_u2(0xb7, methodref);
        let initialized = VType::Object(type_name.to_string());
        for slot in &mut self.stack {
            if *slot == VType::Uninitialized(new_pc as u16) {
                *slot = initialized.clone();
            }
        }
        JType::Object(type_name.to_string())
    }
}
