use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_expr_as(&mut self, expr: &Expr, target: &JType) {
        if let Expr::ArrayInit { elements, .. } = expr
            && let JType::Array(element) = target
        {
            self.emit_int(elements.len() as i32);
            self.emit_new_array(element);
            self.emit_array_init_body(element, elements);
            return;
        }
        let box_target_source = self.expr_type(expr);
        if let JType::Object(wrapper) = target
            && let Some(target_prim) = unboxed_type(target)
            && !box_target_source.is_reference()
            && box_target_source != target_prim
            && let Some(value) = self.const_eval(expr)
            && let Some(coerced) = coerce_const(value, &box_target_source, &target_prim)
        {
            self.emit_constant_class_refs(expr);
            self.emit_const_value(&coerced);
            self.emit_box_to_wrapper(wrapper, &target_prim, expr.line());
            return;
        }
        let ternary_source = self.expr_type(expr);
        let then_source_type = if let Expr::Ternary { then_expr, .. } = expr {
            self.expr_type(then_expr)
        } else {
            ternary_source.clone()
        };
        let else_source_type = if let Expr::Ternary { else_expr, .. } = expr {
            self.expr_type(else_expr)
        } else {
            ternary_source.clone()
        };
        if let Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } = expr
            && ternary_source.is_reference()
            && target.is_reference()
            && ternary_source != *target
            && self.eval_const_int(cond).is_none()
        {
            let else_label = self.new_label();
            let end_label = self.new_label();
            self.set_line(cond.line());
            self.emit_cond_false(cond, else_label);
            self.set_line(then_expr.line());
            self.emit_expr_as(then_expr, target);
            self.emit_goto_chain_follow(end_label);
            self.place_label(else_label);
            self.set_line(else_expr.line());
            self.emit_expr_as(else_expr, target);
            self.place_label(end_label);
            let both_assignable_to_target = self.program.is_assignable(&then_source_type, target)
                && self.program.is_assignable(&else_source_type, target);
            if !both_assignable_to_target {
                if let Some(top) = self.stack.last().cloned() {
                    let merged = vtype_to_jtype(&top);
                    if merged != *target {
                        self.convert_stack_line(&merged, target, Some(expr.line()));
                    }
                }
            }
            return;
        }
        let source = self.expr_type(expr);
        if source != *target
            && let Some(value) = self.const_eval(expr)
            && let Some(coerced) = coerce_const(value, &source, target)
        {
            self.emit_constant_class_refs(expr);
            self.emit_const_value(&coerced);
            return;
        }
        if let Expr::Cast {
            ty,
            extra_bounds,
            expr: inner,
            ..
        } = expr
            && !extra_bounds.is_empty()
        {
            self.emit_cast_expr(ty, extra_bounds, inner, Some(target));
            if target.is_reference() {
                if core::iter::once(ty)
                    .chain(extra_bounds.iter())
                    .any(|bound| bound == target || self.program.is_assignable(bound, target))
                {
                    if let Some(top) = self.stack.last_mut() {
                        *top = VType::from_jtype(target);
                    }
                } else {
                    self.convert_stack_line(ty, target, Some(expr.line()));
                }
            } else {
                self.convert_stack_line(ty, target, Some(expr.line()));
            }
            return;
        }
        let actual_source = self.emit_expr(expr);
        if !target.is_reference()
            && actual_source.is_reference()
            && source.is_reference()
            && unboxed_type(&source).is_some()
        {
            if actual_source != source {
                self.convert_stack_line(&actual_source, &source, Some(expr.line()));
            }
            self.convert_stack_line(&source, target, Some(expr.line()));
        } else if let Expr::Cast {
            ty, extra_bounds, ..
        } = expr
            && !extra_bounds.is_empty()
            && target.is_reference()
            && core::iter::once(ty)
                .chain(extra_bounds.iter())
                .any(|bound| bound == target || self.program.is_assignable(bound, target))
        {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(target);
            }
        } else {
            self.convert_stack_line(&actual_source, target, Some(expr.line()));
        }
    }
    pub(crate) fn emit_box_to_wrapper(&mut self, wrapper: &str, primitive: &JType, line: u32) {
        let descriptor = format!("({})L{wrapper};", primitive.descriptor());
        let value_of = self.pool.methodref(wrapper, "valueOf", &descriptor);
        self.pop_stack();
        if line != 0 {
            self.set_line(line);
        }
        self.emit_u2(0xb8, value_of);
        self.push_stack(VType::Object(wrapper.to_string()));
    }
    pub(crate) fn emit_new_array(&mut self, element: &JType) {
        self.pop_stack();
        let array_ty = JType::Array(Box::new(element.clone()));
        let primitive_code = match element {
            JType::Boolean => Some(4u8),
            JType::Char => Some(5),
            JType::Float => Some(6),
            JType::Double => Some(7),
            JType::Byte => Some(8),
            JType::Short => Some(9),
            JType::Int => Some(10),
            JType::Long => Some(11),
            _ => None,
        };
        if let Some(code) = primitive_code {
            self.emit_u1(0xbc, code);
        } else {
            let class_name = match element {
                JType::Object(name) => name.clone(),
                _ => element.descriptor(),
            };
            let index = self.pool.class(&class_name);
            self.emit_u2(0xbd, index);
        }
        self.push_stack(VType::from_jtype(&array_ty));
    }
    pub(crate) fn emit_array_init_body(&mut self, element: &JType, elements: &[Expr]) {
        let array_ty = JType::Array(Box::new(element.clone()));
        let array_vtype = VType::from_jtype(&array_ty);
        for (index, value) in elements.iter().enumerate() {
            self.emit_op(0x59);
            self.push_stack(array_vtype.clone());
            self.emit_int(index as i32);
            self.emit_expr_as(value, element);
            self.pop_stack();
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_store_opcode(element));
        }
    }
    pub(crate) fn emit_expr_void(&mut self, expr: &Expr) {
        if let Expr::Call {
            callee, args, line, ..
        } = expr
            && self.signature_polymorphic_target(callee, args).is_some()
        {
            self.emit_call_ctx(callee, args, *line, Some(JType::Void));
            return;
        }
        match expr {
            Expr::Assign { op, lhs, rhs, .. } => {
                self.emit_assignment(*op, lhs, rhs, true);
                return;
            }
            Expr::Unary {
                op: op @ (UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec),
                expr: inner,
                ..
            } => {
                self.emit_inc_dec(*op, inner, true);
                return;
            }
            _ => {}
        }
        let ty = self.emit_expr(expr);
        if ty != JType::Void {
            if ty.is_wide() {
                self.emit_op(0x58);
                self.pop_stack();
            } else {
                self.emit_op(0x57);
                self.pop_stack();
            }
        }
    }
}
