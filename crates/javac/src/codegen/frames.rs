use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn frame_locals_with_defined(&self, defined: &[bool], pc: u32) -> Vec<VType> {
        let mut entries: Vec<&LocalVarInfo> = self
            .locals
            .iter()
            .filter(|local| {
                let end = local.end.unwrap_or(u32::MAX);
                !local.is_constant
                    && local.start <= pc
                    && pc < end
                    && defined.get(local.slot as usize).copied().unwrap_or(false)
            })
            .collect();
        entries.sort_by_key(|local| local.slot);
        let mut result = Vec::new();
        let mut expected_slot = 0u16;
        let mut last_slot_taken = 0u16;
        for local in entries {
            let size = local.ty.slots();
            if local.slot < last_slot_taken {
                continue;
            }
            while expected_slot < local.slot {
                result.push(VType::Top);
                expected_slot += 1;
            }
            let mut vtype = VType::from_jtype(&local.ty);
            if local.slot == 0
                && local.name == "this"
                && self.method.is_constructor
                && self.method.flags & ACC_STATIC == 0
            {
                let initialized = self.this_init_pc.is_some_and(|init_pc| pc >= init_pc);
                if !initialized {
                    vtype = VType::UninitializedThis;
                }
            }
            result.push(vtype);
            expected_slot = local.slot + size;
            last_slot_taken = expected_slot;
        }
        result
    }
    pub(crate) fn frame_locals_at(&self, pc: u32) -> Vec<VType> {
        let mut entries: Vec<&LocalVarInfo> = self
            .locals
            .iter()
            .filter(|local| {
                let end = local.end.unwrap_or(u32::MAX);
                !local.is_constant && local.start <= pc && pc < end
            })
            .collect();
        entries.sort_by_key(|local| local.slot);
        let mut result = Vec::new();
        let mut expected_slot = 0u16;
        let mut last_slot_taken = 0u16;
        for local in entries {
            let size = local.ty.slots();
            if local.slot < last_slot_taken {
                continue;
            }
            while expected_slot < local.slot {
                result.push(VType::Top);
                expected_slot += 1;
            }
            let mut vtype = VType::from_jtype(&local.ty);
            if local.slot == 0
                && local.name == "this"
                && self.method.is_constructor
                && self.method.flags & ACC_STATIC == 0
            {
                let initialized = self.this_init_pc.is_some_and(|init_pc| pc >= init_pc);
                if !initialized {
                    vtype = VType::UninitializedThis;
                }
            }
            result.push(vtype);
            expected_slot = local.slot + size;
            last_slot_taken = expected_slot;
            if size == 2 {
                // wide types occupy one verification entry
            }
        }
        result
    }
    pub(crate) fn class_internal_for_name(&self, name: &str) -> Option<String> {
        if let Some(class) = self.program.class_by_name(name) {
            return Some(class.internal_name.clone());
        }
        resolve_type_name(
            &self.class.imports,
            &self.class.wildcard_imports,
            &self.class.package,
            &self.class.declared,
            name,
        )
        .or_else(|| {
            if name.starts_with("java/") {
                Some(name.to_string())
            } else {
                None
            }
        })
    }
    pub(crate) fn dotted_name(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Name(name, _) => Some(name.clone()),
            Expr::Field { receiver, name, .. } => {
                let mut base = Self::dotted_name(receiver)?;
                base.push('.');
                base.push_str(name);
                Some(base)
            }
            _ => None,
        }
    }
    pub(crate) fn receiver_class_name(&self, expr: &Expr) -> Option<String> {
        if let Expr::Name(name, _) = expr {
            if self.active_local(name).is_some() {
                return None;
            }
            if self.lookup_field_in_current(name).is_some() {
                return None;
            }
            return self.class_internal_for_name(name);
        }
        if matches!(expr, Expr::Field { .. }) {
            let dotted = Self::dotted_name(expr)?;
            let first = dotted.split('.').next()?;
            if self.active_local(first).is_some() {
                return None;
            }
            if self.lookup_field_in_current(first).is_some() {
                return None;
            }
            let resolved = self.class_internal_for_name(&dotted)?;
            if self.program.class_by_internal(&resolved).is_some()
                || crate::jdk_lookup::class_info(&resolved).is_some()
                || self.class.declared.values().any(|value| value == &resolved)
                || self.class.imports.values().any(|value| {
                    let slash = value.replace('.', "/");
                    slash == resolved || resolved.starts_with(&format!("{slash}$"))
                })
            {
                return Some(resolved);
            }
        }
        None
    }
    pub(crate) fn closest_capture(&self, name: &str) -> Option<&crate::model::CaptureVar> {
        self.class
            .captured_vars
            .iter()
            .filter(|cap| cap.source == name)
            .min_by_key(|cap| cap.distance)
    }
}
