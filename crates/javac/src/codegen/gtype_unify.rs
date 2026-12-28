use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_expr_typed(&mut self, expr: &Expr) -> JType {
        let actual = self.emit_expr(expr);
        let semantic = self.expr_type(expr);
        if actual != semantic {
            self.convert_stack_line(&actual, &semantic, Some(expr.line()));
        }
        semantic
    }
    pub(crate) fn emit_field_read_semantic(
        &mut self,
        is_static: bool,
        index: u16,
        field: &FieldInfo,
        semantic: &JType,
    ) {
        self.emit_u2(if is_static { 0xb2 } else { 0xb4 }, index);
        self.push_stack(VType::from_jtype(&field.ty));
        if semantic != &field.ty {
            self.convert_stack_line(&field.ty, semantic, None);
        }
    }
    pub(crate) fn call_receiver_gtype(&self, callee: &Expr, info: &MethodInfo) -> Option<GType> {
        match callee {
            Expr::This(_) => Some(self.self_gtype()),
            Expr::Super(_) => Some(self.super_gtype()),
            Expr::QualifiedThis(name, _) => {
                let internal = self.class_internal_for_name(name)?;
                if internal == self.class.internal_name {
                    Some(self.self_gtype())
                } else {
                    Some(GType::object(&internal))
                }
            }
            Expr::QualifiedSuper(name, _) => {
                let internal = self.class_internal_for_name(name)?;
                Some(GType::object(&internal))
            }
            Expr::Name(..) => {
                if info.flags & ACC_STATIC != 0 {
                    Some(GType::object(&info.owner))
                } else {
                    Some(self.self_gtype())
                }
            }
            Expr::Field { receiver, .. } => {
                if let Some(class) = self.receiver_class_name(receiver) {
                    Some(GType::object(&class))
                } else {
                    Some(self.expr_gtype(receiver))
                }
            }
            _ => None,
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn unify_gtype(
        &self,
        pattern: &GType,
        actual: &GType,
        method_params: &[String],
        bindings: &mut BTreeMap<String, GType>,
        bounds: &BTreeMap<String, GType>,
        target_mode: bool,
        glb_mode: bool,
    ) {
        match pattern {
            GType::TypeVar(name) if method_params.iter().any(|param| param == name) => {
                if target_mode && bindings.contains_key(name) {
                    return;
                }
                let value = if matches!(actual, GType::Null) {
                    bounds
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| GType::object("java/lang/Object"))
                } else {
                    box_gtype(actual)
                };
                if let Some(existing) = bindings.get(name).cloned() {
                    if matches!(existing, GType::TypeVar(_)) && !matches!(value, GType::TypeVar(_))
                    {
                        bindings.insert(name.clone(), value);
                        return;
                    }
                    if matches!(value, GType::TypeVar(_)) {
                        return;
                    }
                    let left = existing.erase(bounds);
                    let right = value.erase(bounds);
                    let chosen = if glb_mode {
                        if self.program.is_assignable(&left, &right) {
                            left
                        } else if self.program.is_assignable(&right, &left) {
                            right
                        } else {
                            left
                        }
                    } else {
                        let candidates = self.common_supertype_candidates(&[left, right]);
                        if candidates.len() == 1 {
                            candidates[0].clone()
                        } else {
                            let types: Vec<GType> =
                                candidates.iter().map(GType::from_jtype).collect();
                            bindings.insert(name.clone(), GType::Intersection(types));
                            return;
                        }
                    };
                    bindings.insert(name.clone(), GType::from_jtype(&chosen));
                } else {
                    bindings.insert(name.clone(), value);
                }
            }
            GType::Intersection(patterns) => {
                for pattern in patterns {
                    self.unify_gtype(
                        pattern,
                        actual,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
            }
            GType::Wildcard { upper, lower } => match actual {
                GType::Wildcard {
                    upper: actual_upper,
                    lower: actual_lower,
                } => {
                    self.unify_gtype(
                        upper,
                        actual_upper,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                    if let (Some(lower), Some(actual_lower)) = (lower, actual_lower) {
                        self.unify_gtype(
                            lower,
                            actual_lower,
                            method_params,
                            bindings,
                            bounds,
                            target_mode,
                            true,
                        );
                    }
                }
                _ => {
                    self.unify_gtype(
                        upper,
                        actual,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
            },
            GType::Object { name, args } => match actual {
                GType::Object {
                    name: actual_name,
                    args: actual_args,
                } => {
                    if name == actual_name && args.len() == actual_args.len() {
                        for (left, right) in args.iter().zip(actual_args) {
                            self.unify_gtype(
                                left,
                                right,
                                method_params,
                                bindings,
                                bounds,
                                target_mode,
                                glb_mode,
                            );
                        }
                    } else if !args.is_empty()
                        && name != actual_name
                        && self.program.is_assignable(
                            &JType::Object(actual_name.clone()),
                            &JType::Object(name.clone()),
                        )
                    {
                        if let Some(super_args) = self.gtype_as_super_args(actual, name) {
                            if super_args.len() == args.len() {
                                for (left, right) in args.iter().zip(&super_args) {
                                    self.unify_gtype(
                                        left,
                                        right,
                                        method_params,
                                        bindings,
                                        bounds,
                                        target_mode,
                                        glb_mode,
                                    );
                                }
                            }
                        }
                    }
                }
                GType::Wildcard { upper, .. } => {
                    self.unify_gtype(
                        pattern,
                        upper,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
                GType::Intersection(actual_bounds) => {
                    for bound in actual_bounds {
                        self.unify_gtype(
                            pattern,
                            bound,
                            method_params,
                            bindings,
                            bounds,
                            target_mode,
                            glb_mode,
                        );
                    }
                }
                _ => {}
            },
            GType::Array(element) => {
                if let GType::Array(actual_element) = actual {
                    self.unify_gtype(
                        element,
                        actual_element,
                        method_params,
                        bindings,
                        bounds,
                        target_mode,
                        glb_mode,
                    );
                }
            }
            _ => {}
        }
    }
}
