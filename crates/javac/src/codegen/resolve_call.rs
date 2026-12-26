use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn resolve_call(
        &self,
        callee: &Expr,
        args: &[Expr],
    ) -> Option<(MethodInfo, CallKind)> {
        let arg_types: Vec<JType> = args.iter().map(|arg| self.expr_type(arg)).collect();
        match callee {
            Expr::Name(name, _) => {
                if let Some(mut info) =
                    self.program
                        .resolve_method(&self.class.internal_name, name, &arg_types)
                {
                    info.owner = self.class.internal_name.clone();
                    let kind = if info.flags & ACC_STATIC != 0 {
                        CallKind::Static
                    } else {
                        CallKind::Virtual
                    };
                    return Some((info, kind));
                }
                let mut outer = self.class.outer.clone();
                let mut outer_guard = 0;
                while let Some(outer_name) = outer {
                    outer_guard += 1;
                    if outer_guard > 32 {
                        break;
                    }
                    if let Some(mut info) = self.program.resolve_method_for(
                        &outer_name,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        info.owner = outer_name.clone();
                        let kind = if info.flags & ACC_STATIC != 0 {
                            CallKind::Static
                        } else {
                            CallKind::Virtual
                        };
                        return Some((info, kind));
                    }
                    outer = self
                        .program
                        .class_by_internal(&outer_name)
                        .and_then(|class| class.outer.clone());
                }
                let mut owners = Vec::new();
                if let Some(owner) = self.class.static_imports.get(name) {
                    owners.push(owner.clone());
                }
                owners.extend(self.class.static_wildcard_imports.iter().rev().cloned());
                for owner in owners {
                    if let Some(mut info) = self.program.resolve_method_for(
                        &owner,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        info.flags |= ACC_STATIC;
                        info.owner = owner.clone();
                        return Some((info, CallKind::Static));
                    }
                    if let Some(mut info) =
                        external_method_info(self.program, &owner, name, &arg_types, true)
                    {
                        info.owner = owner.clone();
                        return Some((info, CallKind::Static));
                    }
                }
                if let Some(mut info) = external_method_info(
                    self.program,
                    &self.class.internal_name,
                    name,
                    &arg_types,
                    false,
                ) {
                    if info.owner != "java/lang/Object" {
                        info.owner = self.class.internal_name.clone();
                    }
                    let kind = if info.flags & ACC_STATIC != 0 {
                        CallKind::Static
                    } else {
                        CallKind::Virtual
                    };
                    return Some((info, kind));
                }
                None
            }
            Expr::Field { receiver, name, .. } => {
                if let Expr::QualifiedSuper(target_name, _) = receiver.as_ref() {
                    let class = self
                        .qualified_super_parts(target_name)
                        .map(|(_, lookup)| lookup)
                        .unwrap_or_else(|| self.class.super_name.clone());
                    if let Some(info) = self.program.resolve_method_for(
                        &class,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        return Some((info, CallKind::Special));
                    }
                    if let Some(info) =
                        external_method_info(self.program, &class, name, &arg_types, false)
                    {
                        return Some((info, CallKind::Special));
                    }
                    return None;
                }
                if let Some(class) = self.receiver_class_name(receiver) {
                    if class == "java/lang/Math" {
                        return builtin_math(name, &arg_types).map(|info| (info, CallKind::Static));
                    }
                    if let Some(info) = self.program.resolve_method_for(
                        &class,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        let kind = if info.flags & ACC_STATIC != 0 {
                            CallKind::Static
                        } else {
                            CallKind::Virtual
                        };
                        return Some((info, kind));
                    }
                    if let Some(info) =
                        external_method_info(self.program, &class, name, &arg_types, true)
                    {
                        return Some((info, CallKind::Static));
                    }
                    return None;
                }
                if matches!(receiver.as_ref(), Expr::Super(_)) {
                    if let Some(info) = self.program.resolve_method_for(
                        &self.class.super_name,
                        name,
                        &arg_types,
                        Some(&self.class.internal_name),
                    ) {
                        return Some((info, CallKind::Special));
                    }
                    if let Some(info) = external_method_info(
                        self.program,
                        &self.class.super_name,
                        name,
                        &arg_types,
                        false,
                    ) {
                        return Some((info, CallKind::Special));
                    }
                    return None;
                }
                let receiver_ty = self.expr_type(receiver);
                match receiver_ty.clone() {
                    JType::Array(_) => {
                        if name == "clone" && arg_types.is_empty() {
                            let descriptor = receiver_ty.descriptor();
                            return Some((
                                MethodInfo {
                                    owner: descriptor,
                                    name: "clone".into(),
                                    descriptor: "()Ljava/lang/Object;".into(),
                                    flags: 0,
                                    return_ty: receiver_ty.clone(),
                                    params: Vec::new(),
                                    varargs_generic: false,
                                    is_constructor: false,
                                },
                                CallKind::Virtual,
                            ));
                        }
                        builtin_any_object_method(name, &arg_types)
                            .map(|info| (info, CallKind::Virtual))
                    }
                    JType::Object(class) => {
                        if class == "java/lang/String" || class == "String" {
                            if let Some(info) = builtin_string_method(name, &arg_types) {
                                return Some((info, CallKind::Virtual));
                            }
                        }
                        if class == "java/io/PrintStream" {
                            if let Some(info) = builtin_print_stream(name, &arg_types) {
                                return Some((info, CallKind::Virtual));
                            }
                        }
                        if class == "java/lang/Object" {
                            if name == "toString" && arg_types.is_empty() {
                                return Some((
                                    builtin_object_method("toString", "()Ljava/lang/String;"),
                                    CallKind::Virtual,
                                ));
                            }
                            if name == "equals" && arg_types.len() == 1 {
                                return Some((
                                    builtin_object_method("equals", "(Ljava/lang/Object;)Z"),
                                    CallKind::Virtual,
                                ));
                            }
                        }
                        if let Some(info) = self.program.resolve_method_for(
                            &class,
                            name,
                            &arg_types,
                            Some(&self.class.internal_name),
                        ) {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        if let Some(info) =
                            external_method_info(self.program, &class, name, &arg_types, false)
                        {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        let receiver_gtype = self.expr_gtype(receiver);
                        for candidate in self.gtype_candidates(&receiver_gtype) {
                            let JType::Object(candidate_name) = candidate else {
                                continue;
                            };
                            if candidate_name == class {
                                continue;
                            }
                            if let Some(info) = self.program.resolve_method_for(
                                &candidate_name,
                                name,
                                &arg_types,
                                Some(&self.class.internal_name),
                            ) {
                                let kind = if info.flags & ACC_STATIC != 0 {
                                    CallKind::Static
                                } else {
                                    CallKind::Virtual
                                };
                                return Some((info, kind));
                            }
                            if let Some(info) = external_method_info(
                                self.program,
                                &candidate_name,
                                name,
                                &arg_types,
                                false,
                            ) {
                                let kind = if info.flags & ACC_STATIC != 0 {
                                    CallKind::Static
                                } else {
                                    CallKind::Virtual
                                };
                                return Some((info, kind));
                            }
                        }
                        builtin_any_object_method(name, &arg_types)
                            .map(|info| (info, CallKind::Virtual))
                    }
                    _ => None,
                }
            }
            Expr::Super(_) => None,
            _ => None,
        }
    }
}
