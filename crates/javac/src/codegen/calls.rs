use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn signature_polymorphic_target(
        &self,
        callee: &Expr,
        _args: &[Expr],
    ) -> Option<(String, String)> {
        let Expr::Field { receiver, name, .. } = callee else {
            return None;
        };
        let owner = self.expr_type(receiver).class_name()?.to_string();
        let method_handle = "java/lang/invoke/MethodHandle";
        let var_handle = "java/lang/invoke/VarHandle";
        let base = if owner == method_handle
            || self.program.is_assignable(
                &JType::Object(owner.clone()),
                &JType::Object(method_handle.into()),
            ) {
            method_handle
        } else if owner == var_handle
            || self.program.is_assignable(
                &JType::Object(owner.clone()),
                &JType::Object(var_handle.into()),
            )
        {
            var_handle
        } else {
            return None;
        };
        if base == method_handle && name == "invokeWithArguments" {
            return None;
        }
        let is_poly = sprocket_jdk::methods_named(base, name)
            .any(|sig| sig.is_varargs && !sig.is_static && sig.params == "[Ljava/lang/Object;");
        if !is_poly {
            return None;
        }
        Some((base.to_string(), name.clone()))
    }
    pub(crate) fn emit_sigpoly_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        line: u32,
        owner: &str,
        name: &str,
        return_ty: &JType,
    ) -> JType {
        let Expr::Field { receiver, .. } = callee else {
            return JType::Object("java/lang/Object".into());
        };
        self.emit_expr(receiver);
        let mut arg_types = Vec::with_capacity(args.len());
        for arg in args {
            let ty = if matches!(arg, Expr::NullLit(_)) {
                JType::Object("java/lang/Void".into())
            } else {
                self.expr_type(arg)
            };
            self.emit_expr(arg);
            arg_types.push(ty);
        }
        let mut descriptor = String::from("(");
        for ty in &arg_types {
            descriptor.push_str(&ty.descriptor());
        }
        descriptor.push(')');
        descriptor.push_str(&return_ty.descriptor());
        let methodref = self.pool.methodref(owner, name, &descriptor);
        for _ in 0..=args.len() {
            self.pop_stack();
        }
        self.set_line(line);
        self.emit_u2(0xb6, methodref);
        if *return_ty != JType::Void {
            self.push_stack(VType::from_jtype(return_ty));
        }
        return_ty.clone()
    }
    pub(crate) fn emit_call(&mut self, callee: &Expr, args: &[Expr], line: u32) -> JType {
        self.emit_call_ctx(callee, args, line, None)
    }
    pub(crate) fn emit_call_ctx(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        line: u32,
        return_override: Option<JType>,
    ) -> JType {
        if let Some((owner, name)) = self.signature_polymorphic_target(callee, args) {
            let return_ty =
                return_override.unwrap_or_else(|| JType::Object("java/lang/Object".into()));
            return self.emit_sigpoly_call(callee, args, line, &owner, &name, &return_ty);
        }
        // Constructor chaining super(...)/this(...) is handled in constructors;
        // if encountered elsewhere, compile as a no-op void call.
        if let Expr::Super(_) | Expr::This(_) = callee {
            return JType::Void;
        }
        if let Expr::Field {
            receiver,
            name,
            site_id,
            ..
        } = callee
            && let Expr::QualifiedSuper(target_name, _) = receiver.as_ref()
            && let Some((_, lookup)) = self.qualified_super_parts(target_name)
        {
            let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
            let info = self
                .program
                .resolve_method(&lookup, name, &arg_types)
                .or_else(|| external_method_info(self.program, &lookup, name, &arg_types, false));
            if let Some(info) = info {
                if let Some(accessor) = self
                    .program
                    .qualified_super_accessors
                    .get(site_id)
                    .and_then(|list| list.first())
                    .cloned()
                {
                    if accessor.has_receiver {
                        self.emit_expr(receiver);
                    } else {
                        self.emit_expr(receiver);
                        self.pop_stack();
                        self.emit_op(0x57);
                    }
                    self.emit_arguments(args, Some(&info.params));
                    self.set_line(line);
                    let methodref = self.pool.methodref(
                        &accessor.acc_owner,
                        &accessor.name,
                        &accessor.descriptor,
                    );
                    let pop_count = args.len() + usize::from(accessor.has_receiver);
                    for _ in 0..pop_count {
                        self.pop_stack();
                    }
                    self.emit_u2(0xb8, methodref);
                    if accessor.return_ty != JType::Void {
                        self.push_stack(VType::from_jtype(&accessor.return_ty));
                    }
                    return accessor.return_ty;
                }
            }
        }
        if let Some((info, kind)) = self.resolve_call(callee, args) {
            let pack_varargs = info.flags & sprocket_semantic::model::ACC_VARARGS != 0
                && !info.params.is_empty()
                && (args.len() != info.params.len()
                    || !args.last().is_some_and(|last| {
                        self.program
                            .is_assignable(&self.expr_type(last), info.params.last().unwrap())
                    }));
            match callee {
                Expr::Name(..) => {
                    if kind != CallKind::Static {
                        let outer_owner = info.owner != self.class.internal_name
                            && self.is_enclosing_class(&info.owner);
                        if outer_owner && self.emit_enclosing_instance(&info.owner) {
                            // Receiver already loaded from enclosing instance chain.
                        } else {
                            self.emit_op(0x2a);
                            self.push_stack(self.current_this_vtype());
                        }
                    }
                }
                Expr::Field { receiver, .. } if kind != CallKind::Static => {
                    let receiver_semantic = self.expr_type(receiver);
                    self.emit_expr_typed(receiver);
                    if let JType::Object(owner_name) = JType::Object(info.owner.clone())
                        && !info.owner.starts_with('[')
                        && receiver_semantic != JType::Object(owner_name.clone())
                        && receiver_semantic.is_reference()
                        && !self
                            .program
                            .is_assignable(&receiver_semantic, &JType::Object(owner_name))
                    {
                        self.convert_stack_line(
                            &receiver_semantic,
                            &JType::Object(info.owner.clone()),
                            Some(line),
                        );
                    }
                }
                Expr::Field { receiver, .. } if self.receiver_class_name(receiver).is_none() => {
                    self.emit_expr_void(receiver);
                }
                _ => {}
            }
            let explicit_type_args: &[JType] = match callee {
                Expr::Field { type_args, .. } => type_args,
                _ => &[],
            };
            let expected = self.expected_gtype.take();
            let generic = self.compute_call_generic_cached(callee, args, &info, expected.as_ref());
            let generic_element = generic.param_gtypes.last().and_then(|param| match param {
                GType::Array(element) => Some(element.erase(&generic.bounds)),
                _ => None,
            });
            {
                let call_params: Vec<JType> = generic
                    .param_gtypes
                    .iter()
                    .map(|param| param.erase(&generic.bounds))
                    .collect();
                let params_for_args = if call_params.len() == info.params.len() {
                    Some(call_params.as_slice())
                } else {
                    Some(info.params.as_slice())
                };
                self.emit_invocation_args(
                    args,
                    params_for_args,
                    pack_varargs,
                    info.varargs_generic,
                    explicit_type_args,
                    generic_element,
                );
            }
            let owner = self.call_site_owner(callee, &info);
            let interface_owner =
                self.program.class_by_internal(&owner).is_some_and(|class| {
                    class.flags & sprocket_semantic::model::ACC_INTERFACE != 0
                }) || sprocket_jdk::is_interface(&owner);
            let pop_count = if pack_varargs {
                info.params.len().max(1) + usize::from(kind != CallKind::Static)
            } else {
                args.len() + usize::from(kind != CallKind::Static)
            };
            self.set_line(line);
            if interface_owner && kind == CallKind::Virtual {
                let methodref = if info.owner == "java/lang/Object" {
                    self.pool
                        .interface_methodref_unique(&owner, &info.name, &info.descriptor)
                } else {
                    self.pool
                        .interface_methodref(&owner, &info.name, &info.descriptor)
                };
                for _ in 0..pop_count {
                    self.pop_stack();
                }
                self.emit_u2(0xb9, methodref);
                let count = 1u16
                    + info
                        .params
                        .iter()
                        .map(sprocket_semantic::model::JType::slots)
                        .sum::<u16>();
                self.code.push(count as u8);
                self.code.push(0);
            } else if interface_owner {
                let methodref = self
                    .pool
                    .interface_methodref(&owner, &info.name, &info.descriptor);
                for _ in 0..pop_count {
                    self.pop_stack();
                }
                let opcode = match kind {
                    CallKind::Static => 0xb8,
                    CallKind::Special => 0xb7,
                    CallKind::Virtual => unreachable!(),
                };
                self.emit_u2(opcode, methodref);
            } else {
                let methodref = self.pool.methodref(&owner, &info.name, &info.descriptor);
                for _ in 0..pop_count {
                    self.pop_stack();
                }
                let opcode = match kind {
                    CallKind::Static => 0xb8,
                    CallKind::Special => 0xb7,
                    CallKind::Virtual => 0xb6,
                };
                self.emit_u2(opcode, methodref);
            }
            if info.name == "clone"
                && info.descriptor == "()Ljava/lang/Object;"
                && matches!(info.return_ty, JType::Array(_))
            {
                let result_ty = JType::Object("java/lang/Object".into());
                self.push_stack(VType::from_jtype(&result_ty));
                return result_ty;
            }
            let result_ty = info.return_ty.clone();
            if result_ty != JType::Void {
                self.push_stack(VType::from_jtype(&result_ty));
            }
            result_ty
        } else {
            // Unknown method: emit arguments as side effects and return void.
            for arg in args {
                self.emit_expr_void(arg);
            }
            JType::Void
        }
    }
}
