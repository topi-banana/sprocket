use super::*;

impl<'a> MethodGen<'a> {
    fn intersection_member_gtype(&self, receiver: &Expr) -> Option<GType> {
        let gty = self.expr_gtype(receiver);
        match &gty {
            GType::Intersection(bounds) if bounds.len() > 1 => Some(gty.clone()),
            GType::TypeVar(name) => match self.type_bounds.get(name) {
                Some(GType::Intersection(bounds)) if bounds.len() > 1 => Some(gty.clone()),
                _ => None,
            },
            _ => None,
        }
    }
    fn method_is_generic(&self, info: &MethodInfo) -> bool {
        if let Some(generic) = self.method_generic_info(&info.owner, &info.name, &info.descriptor) {
            return !generic.type_params.is_empty();
        }
        false
    }
    fn method_requires_unchecked(
        &self,
        owner: &str,
        name: &str,
        descriptor: &str,
        args: &[Expr],
    ) -> bool {
        let Some(generic) = self.method_generic_info(owner, name, descriptor) else {
            return false;
        };
        if generic.params.len() != args.len() {
            return false;
        }
        generic.params.iter().zip(args).any(|(formal, arg)| {
            let formal_parameterized = matches!(
                formal,
                GType::Object { args, .. } if !args.is_empty()
            );
            if !formal_parameterized {
                return false;
            }
            match self.expr_gtype(arg) {
                GType::Object { args, .. } => args.is_empty(),
                GType::TypeVar(bound) => self.type_bounds.get(&bound).is_some_and(
                    |bound| matches!(bound, GType::Object { args, .. } if args.is_empty()),
                ),
                _ => false,
            }
        })
    }
    fn refine_unchecked_overload(
        &self,
        owner: &str,
        name: &str,
        args: &[Expr],
        arg_types: &[JType],
        selected: &MethodInfo,
    ) -> Option<MethodInfo> {
        if !self.method_requires_unchecked(owner, name, &selected.descriptor, args) {
            return None;
        }
        let class = self.program.class_by_internal(owner)?;
        let mut best: Option<&sprocket_semantic::model::MethodDecl> = None;
        for method in &class.methods {
            if method.is_constructor
                || method.bridge.is_some()
                || method.name != name
                || method.params.len() != args.len()
                || method.descriptor == selected.descriptor
            {
                continue;
            }
            if self.method_requires_unchecked(owner, &method.name, &method.descriptor, args) {
                continue;
            }
            if !method.params.iter().zip(arg_types).all(|(param, arg)| {
                assignable_with_boxing(arg, &param.ty, self.program.classes_slice())
            }) {
                continue;
            }
            let candidate_more_specific = best.is_none_or(|existing| {
                method
                    .params
                    .iter()
                    .zip(&existing.params)
                    .all(|(left, right)| self.program.is_assignable(&left.ty, &right.ty))
            });
            if candidate_more_specific {
                best = Some(method);
            }
        }
        let method = best?;
        Some(MethodInfo {
            owner: owner.to_string(),
            name: method.name.clone(),
            descriptor: method.descriptor.clone(),
            flags: method.flags,
            return_ty: method.return_ty.clone(),
            params: method.params.iter().map(|param| param.ty.clone()).collect(),
            varargs_generic: false,
            is_constructor: false,
        })
    }
    fn resolve_intersection_method(
        &self,
        receiver: &Expr,
        name: &str,
        arg_types: &[JType],
    ) -> Option<MethodInfo> {
        let gty = self.intersection_member_gtype(receiver)?;
        let mut candidates: Vec<(bool, MethodInfo)> = Vec::new();
        for candidate in self.gtype_candidates(&gty) {
            let JType::Object(candidate_name) = candidate else {
                continue;
            };
            let Some(info) = self
                .program
                .resolve_method_for(
                    &candidate_name,
                    name,
                    arg_types,
                    Some(&self.class.internal_name),
                )
                .or_else(|| {
                    external_method_info(self.program, &candidate_name, name, arg_types, false)
                })
            else {
                continue;
            };
            let is_class = self
                .program
                .class_by_internal(&candidate_name)
                .is_some_and(|class| class.flags & sprocket_semantic::model::ACC_INTERFACE == 0);
            candidates.push((is_class, info));
        }
        if candidates.is_empty() {
            return None;
        }
        let class_candidates: Vec<(bool, MethodInfo)> = candidates
            .iter()
            .filter(|(is_class, _)| *is_class)
            .cloned()
            .collect();
        let pool = if class_candidates.is_empty() {
            candidates
        } else {
            class_candidates
        };
        let nongeneric: Vec<MethodInfo> = pool
            .iter()
            .filter(|(_, info)| !self.method_is_generic(info))
            .map(|(_, info)| info.clone())
            .collect();
        let pool: Vec<MethodInfo> = if nongeneric.is_empty() {
            pool.into_iter().map(|(_, info)| info).collect()
        } else {
            nongeneric
        };
        pool.into_iter()
            .max_by(|left, right| left.owner.cmp(&right.owner))
    }
    pub(crate) fn resolve_call(
        &self,
        callee: &Expr,
        args: &[Expr],
    ) -> Option<(MethodInfo, CallKind)> {
        let key = (
            callee as *const Expr as usize,
            args.as_ptr() as usize,
            args.len(),
        );
        if let Some(cached) = self.resolve_call_cache.borrow().get(&key) {
            return cached.clone();
        }
        let computed = self.resolve_call_uncached(callee, args);
        self.resolve_call_cache
            .borrow_mut()
            .insert(key, computed.clone());
        computed
    }
    fn resolve_call_uncached(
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
                    if let Some(refined) = self.refine_unchecked_overload(
                        &self.class.internal_name,
                        name,
                        args,
                        &arg_types,
                        &info,
                    ) {
                        info = refined;
                    }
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
                        if let Some(info) =
                            self.resolve_intersection_method(receiver, name, &arg_types)
                        {
                            let kind = if info.flags & ACC_STATIC != 0 {
                                CallKind::Static
                            } else {
                                CallKind::Virtual
                            };
                            return Some((info, kind));
                        }
                        let receiver_parameterized = match self.expr_gtype(receiver) {
                            GType::Object { args, .. } => !args.is_empty(),
                            GType::TypeVar(name) => {
                                self.type_bounds
                                    .get(&name)
                                    .is_some_and(|bound| match bound {
                                        GType::Object { args, .. } => !args.is_empty(),
                                        _ => false,
                                    })
                            }
                            _ => false,
                        };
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
                        if let Some(info) = self.program.resolve_method_for_parameterized(
                            &class,
                            name,
                            &arg_types,
                            Some(&self.class.internal_name),
                            receiver_parameterized,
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
