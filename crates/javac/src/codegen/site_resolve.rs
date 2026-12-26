use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn resolve_field_expr(&self, receiver: &Expr, name: &str) -> Option<FieldInfo> {
        if let Expr::QualifiedSuper(target_name, _) = receiver {
            if let Some((_, lookup)) = self.qualified_super_parts(target_name) {
                return resolve_field_in_hierarchy(self.program, &lookup, name);
            }
        }
        if let Some(class) = self.receiver_class_name(receiver) {
            if class == "java/lang/System" {
                let ty = match name {
                    "out" | "err" => JType::Object("java/io/PrintStream".into()),
                    "in" => JType::Object("java/io/InputStream".into()),
                    _ => return None,
                };
                return Some(FieldInfo {
                    owner: class,
                    name: name.to_string(),
                    ty,
                    flags: ACC_STATIC,
                    constant: None,
                });
            }
            if let Some(field) = resolve_field_in_hierarchy(self.program, &class, name) {
                return Some(field);
            }
            return None;
        }
        let receiver_ty = self.expr_type(receiver);
        match receiver_ty {
            JType::Object(class) => {
                if let Some(field) = resolve_field_in_hierarchy(self.program, &class, name) {
                    return Some(field);
                }
                let receiver_gtype = self.expr_gtype(receiver);
                for candidate in self.gtype_candidates(&receiver_gtype) {
                    if let JType::Object(candidate_name) = candidate {
                        if let Some(field) =
                            resolve_field_in_hierarchy(self.program, &candidate_name, name)
                        {
                            return Some(field);
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }
    pub(crate) fn field_site_owner(&self, receiver: &Expr, field: &FieldInfo) -> String {
        if let Some(class) = self.receiver_class_name(receiver) {
            return class;
        }
        match self.expr_type(receiver) {
            JType::Object(class) => class,
            _ => field.owner.clone(),
        }
    }
    pub(crate) fn call_site_owner(&self, callee: &Expr, info: &MethodInfo) -> String {
        match callee {
            Expr::Name(..) => info.owner.clone(),
            Expr::Field { receiver, .. } => {
                if matches!(receiver.as_ref(), Expr::Ternary { .. }) {
                    return info.owner.clone();
                }
                if let Some(class) = self.receiver_class_name(receiver) {
                    class
                } else {
                    match self.expr_type(receiver) {
                        JType::Object(class) => {
                            let is_interface =
                                self.program.class_by_internal(&class).is_some_and(|entry| {
                                    entry.flags & crate::model::ACC_INTERFACE != 0
                                }) || crate::jdk_lookup::is_interface(&class);
                            let capture_receiver = matches!(
                                self.expr_gtype(receiver),
                                GType::Wildcard { .. } | GType::TypeVar(_)
                            );
                            let owner_is_applicable = info.owner == class
                                || self.program.is_assignable(
                                    &JType::Object(class.clone()),
                                    &JType::Object(info.owner.clone()),
                                );
                            if info.owner == "java/lang/Object"
                                && (!is_interface || capture_receiver)
                            {
                                "java/lang/Object".into()
                            } else if !owner_is_applicable
                                && matches!(
                                    self.program.class_by_internal(&info.owner),
                                    Some(owner_class)
                                        if owner_class.flags & crate::model::ACC_INTERFACE != 0
                                )
                            {
                                info.owner.clone()
                            } else {
                                class
                            }
                        }
                        _ => info.owner.clone(),
                    }
                }
            }
            Expr::This(_) => self.class.internal_name.clone(),
            Expr::Super(_) => self.class.super_name.clone(),
            _ => info.owner.clone(),
        }
    }
}
