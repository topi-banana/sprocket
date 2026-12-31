use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_expr(&mut self, expr: &Expr) -> JType {
        if let Some(value) = self.const_eval(expr) {
            let ty = self.expr_type(expr);
            self.emit_constant_class_refs(expr);
            self.emit_const_value(&value);
            return ty;
        }
        match expr {
            Expr::IntLit(value, _) => {
                self.emit_int(*value);
                JType::Int
            }
            Expr::LongLit(value, _) => {
                self.emit_long(*value);
                JType::Long
            }
            Expr::FloatLit(bits, _) => {
                self.emit_float(*bits);
                JType::Float
            }
            Expr::DoubleLit(bits, _) => {
                self.emit_double(*bits);
                JType::Double
            }
            Expr::CharLit(value, _) => {
                self.emit_int(i32::from(*value));
                JType::Char
            }
            Expr::BoolLit(value, _) => {
                self.emit_op(if *value { 0x04 } else { 0x03 });
                self.push_stack(VType::Int);
                JType::Boolean
            }
            Expr::StringLit(value, _) => {
                let index = self.pool.string(value);
                self.emit_ldc(index);
                self.push_stack(VType::Object("java/lang/String".into()));
                JType::Object("java/lang/String".into())
            }
            Expr::NullLit(_) => {
                self.emit_op(0x01);
                self.push_stack(VType::Null);
                JType::Null
            }
            Expr::Name(name, _) => self.emit_name_expr(expr, name),
            Expr::This(_) => {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
                JType::Object(self.class.internal_name.clone())
            }
            Expr::Super(_) => {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
                JType::Object(self.class.super_name.clone())
            }
            Expr::QualifiedThis(name, _) => {
                let target = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone());
                if target == self.class.internal_name || !self.emit_enclosing_instance(&target) {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
                JType::Object(target)
            }
            Expr::QualifiedSuper(name, _) => {
                let target = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.super_name.clone());
                let target_is_interface =
                    self.program
                        .class_by_internal(&target)
                        .is_some_and(|class| {
                            class.flags & sprocket_semantic::model::ACC_INTERFACE != 0
                        });
                if target == self.class.internal_name
                    || target_is_interface
                    || !self.emit_enclosing_instance(&target)
                {
                    self.emit_op(0x2a);
                    self.push_stack(self.current_this_vtype());
                }
                JType::Object(target)
            }
            Expr::SuperQualifier(qualifier, _) => self.emit_expr(qualifier),
            Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } => self.emit_field_expr(expr, receiver, name, *site_id),
            Expr::Call {
                callee, args, line, ..
            } => self.emit_call(callee, args, *line),
            Expr::ClassLit { ty, .. } => {
                let primitive_owner = match ty {
                    JType::Boolean => Some("java/lang/Boolean"),
                    JType::Byte => Some("java/lang/Byte"),
                    JType::Short => Some("java/lang/Short"),
                    JType::Char => Some("java/lang/Character"),
                    JType::Int => Some("java/lang/Integer"),
                    JType::Long => Some("java/lang/Long"),
                    JType::Float => Some("java/lang/Float"),
                    JType::Double => Some("java/lang/Double"),
                    JType::Void => Some("java/lang/Void"),
                    _ => None,
                };
                if let Some(owner) = primitive_owner {
                    let index = self.pool.fieldref(owner, "TYPE", "Ljava/lang/Class;");
                    self.emit_u2(0xb2, index);
                } else {
                    let name = match ty {
                        JType::Object(name) => name.clone(),
                        other => other.descriptor(),
                    };
                    let index = self.pool.class(&name);
                    self.emit_ldc(index);
                }
                self.push_stack(VType::Object("java/lang/Class".into()));
                JType::Object("java/lang/Class".into())
            }
            Expr::New {
                receiver,
                type_name,
                args,
                ..
            } => self.emit_new_expr(expr, receiver, type_name, args),
            Expr::NewArray {
                element,
                dims,
                init,
                ..
            } => {
                let count = if dims.is_empty() {
                    usize::from(init.is_some())
                } else {
                    dims.len()
                };
                let mut array_ty = element.clone();
                for _ in 0..count {
                    array_ty = JType::Array(Box::new(array_ty));
                }
                if let Some(elements) = init {
                    self.emit_int(elements.len() as i32);
                    self.emit_new_array(element);
                    self.emit_array_init_body(element, elements);
                } else if dims.len() == 1 {
                    if let Some(Some(size)) = dims.first() {
                        self.emit_expr_as(size, &JType::Int);
                        self.emit_new_array(element);
                    } else {
                        self.emit_int(0);
                        self.emit_new_array(element);
                    }
                } else if !dims.is_empty() {
                    let all_sized = dims.iter().all(Option::is_some);
                    if all_sized {
                        for size in dims.iter().flatten() {
                            self.emit_expr_as(size, &JType::Int);
                        }
                        let class_index = self.pool.class(&array_ty.descriptor());
                        self.emit_u2(0xc5, class_index);
                        self.code.push(dims.len() as u8);
                        for _ in dims {
                            self.pop_stack();
                        }
                        self.push_stack(VType::from_jtype(&array_ty));
                    } else {
                        let sized_count = dims.iter().take_while(|dim| dim.is_some()).count();
                        for size in dims.iter().take(sized_count).flatten() {
                            self.emit_expr_as(size, &JType::Int);
                        }
                        if sized_count == 1 {
                            let mut component = element.clone();
                            for _ in 0..dims.len().saturating_sub(1) {
                                component = JType::Array(Box::new(component));
                            }
                            self.emit_new_array(&component);
                        } else if sized_count > 1 {
                            let class_index = self.pool.class(&array_ty.descriptor());
                            self.emit_u2(0xc5, class_index);
                            self.code.push(sized_count as u8);
                            for _ in 0..sized_count {
                                self.pop_stack();
                            }
                            self.push_stack(VType::from_jtype(&array_ty));
                        } else {
                            self.emit_int(0);
                            self.emit_new_array(element);
                        }
                    }
                }
                array_ty
            }
            Expr::ArrayAccess { array, index, .. } => {
                let array_ty = self.expr_type(array);
                let element_ty = match &array_ty {
                    JType::Array(element) => element.as_ref().clone(),
                    _ => JType::Object("java/lang/Object".into()),
                };
                self.emit_expr_typed(array);
                self.emit_expr_as(index, &JType::Int);
                self.pop_stack();
                self.pop_stack();
                self.emit_op(array_load_opcode(&element_ty));
                self.push_stack(VType::from_jtype(&element_ty));
                element_ty
            }
            Expr::ArrayInit { elements, .. } => {
                let element = JType::Object("java/lang/Object".into());
                self.emit_int(elements.len() as i32);
                self.emit_new_array(&element);
                self.emit_array_init_body(&element, elements);
                JType::Array(Box::new(element))
            }
            Expr::Instanceof { value, ty, .. } => {
                self.emit_expr(value);
                self.pop_stack();
                let target_name = match ty {
                    JType::Object(name) => name.clone(),
                    _ => ty.descriptor(),
                };
                let index = self.pool.class(&target_name);
                self.emit_u2(0xc1, index);
                self.push_stack(VType::Int);
                JType::Boolean
            }
            Expr::Unary { op, expr, .. } => self.emit_unary(*op, expr),
            Expr::Binary { .. } => self.emit_binary_expr(expr),
            Expr::Assign { op, lhs, rhs, .. } => self.emit_assignment(*op, lhs, rhs, false),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let result_ty = self.expr_type(expr);
                if let Some(condition) = self.eval_const_int(cond) {
                    if condition != 0 {
                        self.emit_expr_as(then_expr, &result_ty);
                    } else {
                        self.emit_expr_as(else_expr, &result_ty);
                    }
                    return result_ty;
                }
                if let Some(cond_value) = self.cond_const_result(cond) {
                    let after_cond = self.new_label();
                    self.set_line(cond.line());
                    if cond_value {
                        self.emit_cond_true(cond, after_cond);
                    } else {
                        self.emit_cond_false(cond, after_cond);
                    }
                    self.place_label(after_cond);
                    let chosen = if cond_value { then_expr } else { else_expr };
                    self.set_line(chosen.line());
                    self.emit_expr_as(chosen, &result_ty);
                    return result_ty;
                }
                let else_label = self.new_label();
                let end_label = self.new_label();
                self.set_line(cond.line());
                self.emit_cond_false(cond, else_label);
                self.set_line(then_expr.line());
                self.emit_expr_as(then_expr, &result_ty);
                self.emit_goto_chain_follow(end_label);
                self.place_label(else_label);
                self.set_line(else_expr.line());
                self.emit_expr_as(else_expr, &result_ty);
                self.place_label(end_label);
                result_ty
            }
            Expr::Cast {
                ty,
                extra_bounds,
                expr,
                ..
            } => self.emit_cast_expr(ty, extra_bounds, expr, None),
        }
    }
}
