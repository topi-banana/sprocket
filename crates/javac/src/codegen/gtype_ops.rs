use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn class_generic_info(&self, name: &str) -> Option<ClassGeneric> {
        if let Some(class) = self.program.class_by_internal(name) {
            return class.signature.as_deref().map(parse_class_signature);
        }
        sprocket_jdk::generic::class_signature(name).map(parse_class_signature)
    }
    pub(crate) fn method_generic_info(
        &self,
        owner: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<MethodGeneric> {
        if let Some(class) = self.program.class_by_internal(owner) {
            return class
                .methods
                .iter()
                .find(|method| method.name == name && method.descriptor == descriptor)
                .and_then(|method| method.signature.as_deref())
                .map(parse_method_signature);
        }
        sprocket_jdk::generic::method_signature(owner, name, descriptor).map(parse_method_signature)
    }
    pub(crate) fn self_gtype(&self) -> GType {
        let args = self
            .class_generic_info(&self.class.internal_name)
            .map(|info| {
                info.type_params
                    .iter()
                    .map(|(name, _)| GType::TypeVar(name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        GType::object_with_args(&self.class.internal_name, args)
    }
    pub(crate) fn super_gtype(&self) -> GType {
        if let Some(info) = self.class_generic_info(&self.class.internal_name) {
            let map: BTreeMap<String, GType> = info
                .type_params
                .iter()
                .map(|(name, _)| (name.clone(), GType::TypeVar(name.clone())))
                .collect();
            return info.super_ty.substitute(&map);
        }
        GType::object(&self.class.super_name)
    }
    pub(crate) fn gtype_as_super_args(&self, gty: &GType, target: &str) -> Option<Vec<GType>> {
        match gty {
            GType::Intersection(bounds) => {
                for bound in bounds {
                    if let Some(args) = self.gtype_as_super_args(bound, target) {
                        return Some(args);
                    }
                }
                return None;
            }
            GType::Wildcard { upper, .. } => {
                return self.gtype_as_super_args(upper, target);
            }
            GType::TypeVar(name) => {
                if let Some(bound) = self.type_bounds.get(name) {
                    return self.gtype_as_super_args(bound, target);
                }
                return None;
            }
            _ => {}
        }
        let GType::Object { name, args } = gty else {
            return None;
        };
        if name == target {
            return Some(args.clone());
        }
        let info = self.class_generic_info(name)?;
        let map: BTreeMap<String, GType> = info
            .type_params
            .iter()
            .map(|(param, _)| param.clone())
            .zip(args.iter().cloned())
            .collect();
        let mut supers = Vec::new();
        supers.push(info.super_ty.clone());
        supers.extend(info.interfaces.iter().cloned());
        for sup in supers {
            let substituted = sup.substitute(&map);
            if let GType::Object {
                name: sup_name,
                args: sup_args,
            } = &substituted
            {
                if sup_name == target {
                    return Some(sup_args.clone());
                }
                if let Some(found) = self.gtype_as_super_args(&substituted, target) {
                    return Some(found);
                }
            }
        }
        None
    }
    pub(crate) fn gtype_candidates(&self, gty: &GType) -> Vec<JType> {
        match gty {
            GType::Intersection(bounds) => {
                let mut out = Vec::new();
                for bound in bounds {
                    for candidate in self.gtype_candidates(bound) {
                        if !out.contains(&candidate) {
                            out.push(candidate);
                        }
                    }
                }
                out
            }
            GType::Wildcard { upper, .. } => self.gtype_candidates(upper),
            GType::TypeVar(name) => {
                if let Some(bound) = self.type_bounds.get(name) {
                    self.gtype_candidates(bound)
                } else {
                    alloc::vec![JType::Object("java/lang/Object".into())]
                }
            }
            GType::Object { name, .. } => alloc::vec![JType::Object(name.clone())],
            GType::Array(_) => alloc::vec![gty.erase(&self.type_bounds)],
            GType::Primitive(ty) => alloc::vec![ty.clone()],
            _ => Vec::new(),
        }
    }
    pub(crate) fn unwrap_bound_gtype(&self, gty: &GType) -> GType {
        match gty {
            GType::Wildcard { upper, .. } => self.unwrap_bound_gtype(upper),
            other => other.clone(),
        }
    }
    pub(crate) fn gtype_is_subtype(&self, from: &GType, to: &GType) -> bool {
        let from = self.unwrap_bound_gtype(from);
        let to = self.unwrap_bound_gtype(to);
        if from == to {
            return true;
        }
        if let GType::Intersection(bounds) = &to {
            return bounds
                .iter()
                .all(|bound| self.gtype_is_subtype(&from, bound));
        }
        if let GType::Intersection(bounds) = &from {
            return bounds.iter().any(|bound| self.gtype_is_subtype(bound, &to));
        }
        if let GType::TypeVar(name) = &from {
            return match self.type_bounds.get(name) {
                Some(bound) => self.gtype_is_subtype(bound, &to),
                None => self.gtype_is_subtype(&GType::object("java/lang/Object"), &to),
            };
        }
        if matches!(to, GType::TypeVar(_)) {
            return false;
        }
        match (&from, &to) {
            (GType::Primitive(left), GType::Primitive(right)) => left == right,
            (GType::Object { name: left, .. }, GType::Object { name: right, .. }) => {
                left == right
                    || self
                        .program
                        .is_assignable(&JType::Object(left.clone()), &JType::Object(right.clone()))
            }
            _ => {
                let left = from.erase(&self.type_bounds);
                let right = to.erase(&self.type_bounds);
                if left == right {
                    return true;
                }
                if from.is_reference() && to.is_reference() {
                    self.program.is_assignable(&left, &right)
                } else {
                    false
                }
            }
        }
    }
    pub(crate) fn intersect_gtypes(&self, left: &GType, right: &GType) -> GType {
        let left_bound = self.unwrap_bound_gtype(left);
        let right_bound = self.unwrap_bound_gtype(right);
        if self.gtype_is_subtype(&left_bound, &right_bound) {
            return left_bound;
        }
        if self.gtype_is_subtype(&right_bound, &left_bound) {
            return right_bound;
        }
        let mut bounds = Vec::new();
        let mut add = |bound: GType| {
            let erased = bound.erase(&self.type_bounds);
            if !bounds
                .iter()
                .any(|existing: &GType| existing.erase(&self.type_bounds) == erased)
            {
                bounds.push(bound);
            }
        };
        match left_bound {
            GType::Intersection(items) => {
                for item in items {
                    add(item);
                }
            }
            other => add(other),
        }
        match right_bound {
            GType::Intersection(items) => {
                for item in items {
                    add(item);
                }
            }
            other => add(other),
        }
        GType::Intersection(bounds)
    }
    pub(crate) fn capture_type_argument(&self, actual: &GType, formal_bound: &GType) -> GType {
        match actual {
            GType::Wildcard { upper, lower } => {
                let unbounded = matches!(
                    upper.as_ref(),
                    GType::Object { name, args }
                        if name == "java/lang/Object" && args.is_empty()
                );
                let formal = self.unwrap_bound_gtype(formal_bound);
                let new_upper = if unbounded {
                    formal
                } else {
                    self.intersect_gtypes(&formal, upper)
                };
                GType::Wildcard {
                    upper: Box::new(new_upper),
                    lower: lower.clone(),
                }
            }
            other => other.clone(),
        }
    }
    pub(crate) fn bind_class_type_args(
        &self,
        owner_info: &ClassGeneric,
        actual_args: &[GType],
    ) -> BTreeMap<String, GType> {
        let mut bindings: BTreeMap<String, GType> = BTreeMap::new();
        for (index, (name, formal_bound)) in owner_info.type_params.iter().enumerate() {
            let formal = formal_bound.substitute(&bindings);
            let binding = match actual_args.get(index) {
                Some(actual) => self.capture_type_argument(actual, &formal),
                None => GType::TypeVar(name.clone()),
            };
            bindings.insert(name.clone(), binding);
        }
        bindings
    }
    pub(crate) fn class_bounds_map(&self, name: &str) -> BTreeMap<String, GType> {
        self.class_generic_info(name)
            .map(|info| info.bounds)
            .unwrap_or_default()
    }
    pub(crate) fn field_gtype_from(
        &self,
        owner: &str,
        name: &str,
        fallback: &JType,
        receiver_gtype: Option<&GType>,
    ) -> GType {
        let raw = if let Some(class) = self.program.class_by_internal(owner) {
            class
                .fields
                .iter()
                .find(|field| field.name == name)
                .and_then(|field| field.signature.as_deref())
                .map(parse_field_signature)
        } else {
            None
        };
        let raw = raw.or_else(|| {
            sprocket_jdk::generic::field_signature(owner, name, &fallback.descriptor())
                .map(parse_field_signature)
        });
        let raw = raw.unwrap_or_else(|| GType::from_jtype(fallback));
        if let Some(receiver) = receiver_gtype {
            if let Some(owner_args) = self.gtype_as_super_args(receiver, owner) {
                let map = self
                    .class_generic_info(owner)
                    .map(|info| self.bind_class_type_args(&info, &owner_args))
                    .unwrap_or_default();
                return raw.substitute(&map);
            }
        }
        raw
    }
    pub(crate) fn semantic_field_type(&self, receiver: Option<&Expr>, field: &FieldInfo) -> JType {
        let receiver_gtype = if let Some(receiver) = receiver {
            if let Some(class) = self.receiver_class_name(receiver) {
                GType::object(&class)
            } else {
                self.expr_gtype(receiver)
            }
        } else {
            self.self_gtype()
        };
        self.field_gtype_from(&field.owner, &field.name, &field.ty, Some(&receiver_gtype))
            .erase(&self.type_bounds)
    }
}
