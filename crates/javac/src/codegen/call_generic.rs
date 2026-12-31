use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn compute_call_generic_cached(
        &self,
        callee: &Expr,
        args: &[Expr],
        info: &MethodInfo,
        expected: Option<&GType>,
    ) -> CallGenericInfo {
        if expected.is_none() {
            let key = (
                callee as *const Expr as usize,
                args.as_ptr() as usize,
                args.len(),
            );
            if let Some(cached) = self.call_generic_cache.borrow().get(&key) {
                return cached.clone();
            }
            let computed = self.compute_call_generic(callee, args, info, None);
            self.call_generic_cache
                .borrow_mut()
                .insert(key, computed.clone());
            return computed;
        }
        self.compute_call_generic(callee, args, info, expected)
    }
    pub(crate) fn compute_call_generic(
        &self,
        callee: &Expr,
        args: &[Expr],
        info: &MethodInfo,
        expected: Option<&GType>,
    ) -> CallGenericInfo {
        let mut bounds = self.type_bounds.clone();
        let owner_bounds = self.class_bounds_map(&info.owner);
        for (name, bound) in &owner_bounds {
            bounds.insert(name.clone(), bound.clone());
        }
        let receiver_gtype = self.call_receiver_gtype(callee, info);
        let owner_bindings: BTreeMap<String, GType> = match (
            receiver_gtype.as_ref(),
            self.class_generic_info(&info.owner),
        ) {
            (Some(receiver), Some(owner_info)) => {
                let actual = self
                    .gtype_as_super_args(receiver, &info.owner)
                    .unwrap_or_default();
                self.bind_class_type_args(&owner_info, &actual)
            }
            _ => BTreeMap::new(),
        };
        let method_generic = self.method_generic_info(&info.owner, &info.name, &info.descriptor);
        let Some(method_generic) = method_generic else {
            return CallGenericInfo {
                return_gtype: GType::from_jtype(&info.return_ty),
                param_gtypes: info.params.iter().map(GType::from_jtype).collect(),
                bounds,
                return_erased: info.return_ty.clone(),
            };
        };
        for (name, bound) in &method_generic.bounds {
            bounds.insert(name.clone(), bound.substitute(&owner_bindings));
        }
        let params_pattern: Vec<GType> = method_generic
            .params
            .iter()
            .map(|param| param.substitute(&owner_bindings))
            .collect();
        let ret_pattern = method_generic.ret.substitute(&owner_bindings);
        let method_params: Vec<String> = method_generic
            .type_params
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        let mut bindings: BTreeMap<String, GType> = BTreeMap::new();
        let arg_gtypes: Vec<GType> = args.iter().map(|arg| self.expr_gtype(arg)).collect();
        let pack_varargs = self.should_pack_varargs(Some(info), args, &info.params);
        let is_varargs = info.flags & sprocket_semantic::model::ACC_VARARGS != 0
            && matches!(params_pattern.last(), Some(GType::Array(_)));
        if is_varargs && pack_varargs {
            let fixed = params_pattern.len().saturating_sub(1);
            for index in 0..fixed.min(arg_gtypes.len()) {
                self.unify_gtype(
                    &params_pattern[index],
                    &arg_gtypes[index],
                    &method_params,
                    &mut bindings,
                    &bounds,
                    false,
                    false,
                );
            }
            if let Some(GType::Array(element_pattern)) = params_pattern.last() {
                for actual in arg_gtypes.iter().skip(fixed) {
                    self.unify_gtype(
                        element_pattern,
                        actual,
                        &method_params,
                        &mut bindings,
                        &bounds,
                        false,
                        false,
                    );
                }
            }
        } else {
            for index in 0..params_pattern.len().min(arg_gtypes.len()) {
                self.unify_gtype(
                    &params_pattern[index],
                    &arg_gtypes[index],
                    &method_params,
                    &mut bindings,
                    &bounds,
                    false,
                    false,
                );
            }
        }
        if let Some(expected) = expected {
            self.unify_gtype(
                &ret_pattern,
                expected,
                &method_params,
                &mut bindings,
                &bounds,
                true,
                false,
            );
        }
        for (name, _) in &method_generic.type_params {
            if !bindings.contains_key(name) {
                bindings.insert(name.clone(), GType::TypeVar(name.clone()));
            }
        }
        let mut combined = owner_bindings;
        combined.extend(bindings);
        let return_gtype = method_generic.ret.substitute(&combined);
        let param_gtypes: Vec<GType> = method_generic
            .params
            .iter()
            .map(|param| param.substitute(&combined))
            .collect();
        let param_gtypes = if param_gtypes.len() == info.params.len() {
            param_gtypes
        } else {
            info.params.iter().map(GType::from_jtype).collect()
        };
        let return_erased = return_gtype.erase(&bounds);
        CallGenericInfo {
            return_gtype,
            param_gtypes,
            bounds,
            return_erased,
        }
    }
}
