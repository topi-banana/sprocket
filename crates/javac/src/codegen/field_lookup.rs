use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn lookup_field_in_current(&self, name: &str) -> Option<FieldInfo> {
        if let Some(field) =
            resolve_field_in_hierarchy(self.program, &self.class.internal_name, name)
        {
            return Some(field);
        }
        if let Some(cap) = self.closest_capture(name) {
            return Some(FieldInfo {
                owner: self.class.internal_name.clone(),
                name: cap.field.clone(),
                ty: cap.ty.clone(),
                flags: sprocket_semantic::model::ACC_FINAL
                    | sprocket_semantic::model::ACC_SYNTHETIC,
                constant: None,
            });
        }
        let mut class_name = self.class.internal_name.clone();
        let mut guard = 0;
        while guard < 32 {
            guard += 1;
            let Some(class) = self.program.class_by_internal(&class_name) else {
                break;
            };
            let Some(outer) = class.outer.clone() else {
                break;
            };
            if let Some(field) = resolve_field_in_hierarchy(self.program, &outer, name) {
                return Some(field);
            }
            class_name = outer;
        }
        self.lookup_static_import_field(name)
            .map(|(field, _)| field)
    }
    pub(crate) fn lookup_static_import_field(&self, name: &str) -> Option<(FieldInfo, String)> {
        if let Some(owner) = self.class.static_imports.get(name) {
            if let Some(mut field) = external_field_info(self.program, owner, name, true)
                .or_else(|| self.program.resolve_field(owner, name))
            {
                field.owner = owner.clone();
                return Some((field, owner.clone()));
            }
        }
        for owner in self.class.static_wildcard_imports.iter().rev() {
            if let Some(mut field) = external_field_info(self.program, owner, name, true)
                .or_else(|| self.program.resolve_field(owner, name))
            {
                field.owner = owner.clone();
                return Some((field, owner.clone()));
            }
        }
        None
    }
    pub(crate) fn lookup_field_chain(&self, name: &str) -> Option<(FieldInfo, Vec<String>)> {
        if let Some(field) =
            resolve_field_in_hierarchy(self.program, &self.class.internal_name, name)
        {
            return Some((field, Vec::new()));
        }
        if let Some(cap) = self.closest_capture(name) {
            return Some((
                FieldInfo {
                    owner: self.class.internal_name.clone(),
                    name: cap.field.clone(),
                    ty: cap.ty.clone(),
                    flags: sprocket_semantic::model::ACC_FINAL
                        | sprocket_semantic::model::ACC_SYNTHETIC,
                    constant: None,
                },
                Vec::new(),
            ));
        }
        let mut class_name = self.class.internal_name.clone();
        let mut chain: Vec<String> = Vec::new();
        let mut guard = 0;
        while guard < 32 {
            guard += 1;
            let class = self.program.class_by_internal(&class_name)?;
            let outer = class.outer.clone()?;
            chain.push(outer.clone());
            if let Some(field) = resolve_field_in_hierarchy(self.program, &outer, name) {
                return Some((field, chain));
            }
            class_name = outer;
        }
        None
    }
}
