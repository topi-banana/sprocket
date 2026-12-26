use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_string_concat(&mut self, lhs: &Expr, rhs: &Expr) -> JType {
        let mut parts: Vec<&Expr> = Vec::new();
        self.flatten_concat(lhs, &mut parts);
        self.flatten_concat(rhs, &mut parts);
        self.emit_concat_parts(&parts, &JType::Object("java/lang/String".into()), false)
    }
    pub(crate) fn emit_concat_parts(
        &mut self,
        parts: &[&Expr],
        return_ty: &JType,
        first_on_stack: bool,
    ) -> JType {
        let mut recipe = String::new();
        let mut dynamic_exprs: Vec<&Expr> = Vec::new();
        let mut dynamic_already: Vec<bool> = Vec::new();
        let mut dynamic_convert: Vec<bool> = Vec::new();
        let mut dynamic_raw: Vec<bool> = Vec::new();
        let mut arg_types: Vec<JType> = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let already_loaded = index == 0 && first_on_stack;
            if !already_loaded {
                if matches!(part, Expr::NullLit(_)) {
                    recipe.push_str("null");
                    continue;
                }
                if let Some(value) = self.lowered_const_value(part) {
                    let part_ty = self.expr_type(part);
                    if let Some(text) = const_display(&value, &part_ty) {
                        if text.is_empty() {
                            continue;
                        }
                        if text.contains('\u{0001}') || text.contains('\u{0002}') {
                            recipe.push('\u{0002}');
                        } else {
                            recipe.push_str(&text);
                        }
                        continue;
                    }
                }
            }
            recipe.push('\u{0001}');
            let (ty, raw) = self.concat_part_type(part);
            let convert = ty.is_reference() && !is_string_concat_reference(&ty);
            let arg_ty = if convert {
                JType::Object("java/lang/String".into())
            } else {
                ty
            };
            arg_types.push(arg_ty);
            dynamic_exprs.push(part);
            dynamic_already.push(already_loaded);
            dynamic_convert.push(convert);
            dynamic_raw.push(raw);
        }
        for index in 0..dynamic_exprs.len() {
            let expr = dynamic_exprs[index];
            if !dynamic_already[index] {
                let saved_raw = self.raw_field_access;
                self.raw_field_access = dynamic_raw[index];
                self.emit_expr(expr);
                self.raw_field_access = saved_raw;
            }
            if dynamic_convert[index] {
                let value_of = self.pool.methodref(
                    "java/lang/String",
                    "valueOf",
                    "(Ljava/lang/Object;)Ljava/lang/String;",
                );
                self.pop_stack();
                self.emit_u2(0xb8, value_of);
                self.push_stack(VType::Object("java/lang/String".into()));
            }
        }
        let mut descriptor = String::from("(");
        for ty in &arg_types {
            descriptor.push_str(&ty.descriptor());
        }
        descriptor.push(')');
        descriptor.push_str(&return_ty.descriptor());
        let bootstrap = BootstrapMethod::StringConcat {
            recipe: recipe.clone(),
        };
        let bootstrap_index = if let Some(index) = self
            .bootstraps
            .iter()
            .position(|existing| existing == &bootstrap)
        {
            index as u16
        } else {
            let index = self.bootstraps.len() as u16;
            self.bootstraps.push(bootstrap);
            index
        };
        let indy =
            self.pool
                .invoke_dynamic(bootstrap_index, "makeConcatWithConstants", &descriptor);
        for _ in &arg_types {
            self.pop_stack();
        }
        self.emit_u2(0xba, indy);
        self.code.extend_from_slice(&[0, 0]);
        self.push_stack(VType::from_jtype(return_ty));
        return_ty.clone()
    }
    pub(crate) fn emit_string_concat_with_lhs(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        target_ty: &JType,
    ) -> JType {
        let mut parts: Vec<&Expr> = Vec::new();
        parts.push(lhs);
        self.flatten_concat(rhs, &mut parts);
        self.emit_concat_parts(&parts, target_ty, true)
    }
    pub(crate) fn concat_part_type(&self, expr: &Expr) -> (JType, bool) {
        match expr {
            Expr::Field { receiver, name, .. } => {
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let semantic = self.semantic_field_type(Some(receiver), &field);
                    if semantic != field.ty {
                        return (field.ty, true);
                    }
                }
            }
            Expr::Name(name, _) => {
                if self.active_local(name).is_none()
                    && let Some(field) = self.lookup_field_in_current(name)
                {
                    let semantic = self.semantic_field_type(None, &field);
                    if semantic != field.ty {
                        return (field.ty, true);
                    }
                }
            }
            _ => {}
        }
        (self.expr_type(expr), false)
    }
    pub(crate) fn flatten_concat<'b>(&self, expr: &'b Expr, parts: &mut Vec<&'b Expr>) {
        if let Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        } = expr
        {
            if self.eval_const(expr).is_some() {
                parts.push(expr);
                return;
            }
            if is_string(&self.expr_type(lhs)) {
                self.flatten_concat(lhs, parts);
            } else {
                parts.push(lhs);
            }
            if is_string(&self.expr_type(rhs)) {
                self.flatten_concat(rhs, parts);
            } else {
                parts.push(rhs);
            }
        } else {
            parts.push(expr);
        }
    }
}
