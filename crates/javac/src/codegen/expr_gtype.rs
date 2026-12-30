use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn expr_gtype(&self, expr: &Expr) -> GType {
        match expr {
            Expr::This(_) => self.self_gtype(),
            Expr::Super(_) => self.super_gtype(),
            Expr::QualifiedThis(name, _) => {
                let internal = self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.internal_name.clone());
                if internal == self.class.internal_name {
                    self.self_gtype()
                } else {
                    GType::object(&internal)
                }
            }
            Expr::QualifiedSuper(name, _) => GType::object(
                &self
                    .class_internal_for_name(name)
                    .unwrap_or_else(|| self.class.super_name.clone()),
            ),
            Expr::Name(name, _) => {
                if let Some(gty) = self.active_local_gtype(name) {
                    return gty;
                }
                if let Some((ty, _)) = self.class.local_constants.get(name) {
                    return GType::from_jtype(ty);
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    let receiver = self.self_gtype();
                    return self.field_gtype_from(&field.owner, name, &field.ty, Some(&receiver));
                }
                if let Some(class) = self.class_internal_for_name(name) {
                    return GType::object(&class);
                }
                GType::object("java/lang/Object")
            }
            Expr::Field { receiver, name, .. } => {
                if name == "length" && matches!(self.expr_type(receiver), JType::Array(_)) {
                    return GType::Primitive(JType::Int);
                }
                if let Some(field) = self.resolve_field_expr(receiver, name) {
                    let receiver_gtype = if let Some(class) = self.receiver_class_name(receiver) {
                        GType::object(&class)
                    } else {
                        self.expr_gtype(receiver)
                    };
                    return self.field_gtype_from(
                        &field.owner,
                        name,
                        &field.ty,
                        Some(&receiver_gtype),
                    );
                }
                GType::from_jtype(&self.expr_type(expr))
            }
            Expr::Call { callee, args, .. } => {
                if args.is_empty()
                    && let Expr::Field { receiver, name, .. } = callee.as_ref()
                    && name == "getClass"
                {
                    let receiver_ty = self.expr_gtype(receiver).erase(&self.type_bounds);
                    let upper = if receiver_ty == JType::Null || receiver_ty == JType::Void {
                        GType::object("java/lang/Object")
                    } else {
                        GType::from_jtype(&receiver_ty)
                    };
                    return GType::object_with_args(
                        "java/lang/Class",
                        alloc::vec![GType::wildcard_extends(upper)],
                    );
                }
                if let Some((info, _)) = self.resolve_call(callee, args) {
                    self.compute_call_generic_cached(callee, args, &info, None)
                        .return_gtype
                } else {
                    GType::object("java/lang/Object")
                }
            }
            Expr::New {
                type_sig,
                type_name,
                ..
            } => {
                if let Some(sig) = type_sig {
                    let parsed = parse_type_signature(sig);
                    if parsed.is_reference() {
                        parsed
                    } else {
                        GType::object(type_name)
                    }
                } else {
                    GType::object(type_name)
                }
            }
            Expr::Cast { ty, .. } => GType::from_jtype(ty),
            Expr::ArrayAccess { array, .. } => match self.expr_gtype(array) {
                GType::Array(element) => *element,
                _ => GType::object("java/lang/Object"),
            },
            Expr::NewArray { element, .. } => GType::Array(Box::new(GType::from_jtype(element))),
            Expr::ArrayInit { .. } => GType::Array(Box::new(GType::object("java/lang/Object"))),
            Expr::StringLit(..) => GType::object("java/lang/String"),
            Expr::NullLit(_) => GType::Null,
            Expr::BoolLit(..) => GType::Primitive(JType::Boolean),
            Expr::IntLit(..) => GType::Primitive(JType::Int),
            Expr::LongLit(..) => GType::Primitive(JType::Long),
            Expr::FloatLit(..) => GType::Primitive(JType::Float),
            Expr::DoubleLit(..) => GType::Primitive(JType::Double),
            Expr::CharLit(..) => GType::Primitive(JType::Char),
            Expr::Instanceof { .. } => GType::Primitive(JType::Boolean),
            Expr::ClassLit { ty, .. } => {
                let arg = if ty.is_reference() {
                    GType::from_jtype(ty)
                } else {
                    GType::from_jtype(&box_if_primitive(ty))
                };
                GType::object_with_args("java/lang/Class", alloc::vec![arg])
            }
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => {
                let left = self.expr_gtype(then_expr);
                let right = self.expr_gtype(else_expr);
                if left == right {
                    left
                } else {
                    let left_erased = left.erase(&self.type_bounds);
                    let right_erased = right.erase(&self.type_bounds);
                    let candidates = self.common_supertype_candidates(&[left_erased, right_erased]);
                    if candidates.len() == 1 {
                        GType::from_jtype(&candidates[0])
                    } else {
                        GType::Intersection(candidates.iter().map(GType::from_jtype).collect())
                    }
                }
            }
            _ => GType::from_jtype(&self.expr_type(expr)),
        }
    }
    pub(crate) fn ternary_type(&self, then_expr: &Expr, else_expr: &Expr) -> JType {
        let then_ty = self.expr_type(then_expr);
        let else_ty = self.expr_type(else_expr);
        if then_ty == else_ty {
            return then_ty;
        }
        let then_unboxed = unboxed_type(&then_ty);
        let else_unboxed = unboxed_type(&else_ty);
        if let (Some(then_prim), Some(else_prim)) = (&then_unboxed, &else_unboxed) {
            if is_numeric_type(then_prim) && is_numeric_type(else_prim) {
                if let Some(small) =
                    subrange_conditional_type(then_prim, else_prim, then_expr, else_expr, self)
                {
                    return small;
                }
                return numeric_promote(then_prim, else_prim);
            }
            if *then_prim == JType::Boolean && *else_prim == JType::Boolean {
                return JType::Boolean;
            }
        }
        let then_boxed = box_if_primitive(&then_ty);
        let else_boxed = box_if_primitive(&else_ty);
        if then_boxed == JType::Null {
            return else_boxed;
        }
        if else_boxed == JType::Null {
            return then_boxed;
        }
        if then_boxed == else_boxed {
            return then_boxed;
        }
        if matches!(&then_boxed, JType::Object(_) | JType::Array(_))
            && matches!(&else_boxed, JType::Object(_) | JType::Array(_))
        {
            return self.common_supertype_of(&[then_boxed, else_boxed]);
        }
        JType::Object("java/lang/Object".into())
    }
    pub(crate) fn lvalue_type(&self, lhs: &Expr) -> JType {
        match lhs {
            Expr::Name(name, _) => {
                if let Some((_, ty)) = self.active_local(name) {
                    return ty;
                }
                if let Some(field) = self.lookup_field_in_current(name) {
                    return self.semantic_field_type(None, &field);
                }
                JType::Int
            }
            Expr::Field { receiver, name, .. } => self
                .resolve_field_expr(receiver, name)
                .map_or(JType::Int, |field| {
                    self.semantic_field_type(Some(receiver), &field)
                }),
            _ => self.expr_type(lhs),
        }
    }
}
