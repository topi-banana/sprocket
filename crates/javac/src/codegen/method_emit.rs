use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_method(&mut self) {
        self.type_bounds.clear();
        let mut enclosing = self.class.internal_name.clone();
        let mut guard = 0;
        while guard < 32 {
            guard += 1;
            let Some(class) = self.program.class_by_internal(&enclosing) else {
                break;
            };
            if let Some(class_generic) = self.class_generic_info(&enclosing) {
                for (name, bound) in class_generic.bounds {
                    self.type_bounds.entry(name).or_insert(bound);
                }
            }
            let Some(outer) = class.outer.clone() else {
                break;
            };
            enclosing = outer;
        }
        let method_generic = self.method.signature.as_deref().map(parse_method_signature);
        if let Some(method_generic) = &method_generic {
            for (name, bound) in &method_generic.bounds {
                self.type_bounds.insert(name.clone(), bound.clone());
            }
        }
        self.push_scope();
        let is_static = self.method.flags & ACC_STATIC != 0;
        let mut next_slot = 0u16;
        if !is_static {
            let this_ty = JType::Object(self.class.internal_name.clone());
            self.declare_local("this", this_ty, next_slot, 0);
            let this_gtype = self.self_gtype();
            if let Some(local) = self.locals.last_mut() {
                local.gty = this_gtype;
            }
            next_slot += 1;
        }
        for (index, param) in self.method.params.iter().enumerate() {
            let size = param.ty.slots();
            self.declare_local(&param.name, param.ty.clone(), next_slot, 0);
            let param_gtype = method_generic
                .as_ref()
                .and_then(|generic| generic.params.get(index))
                .cloned()
                .unwrap_or_else(|| GType::from_jtype(&param.ty));
            if let Some(local) = self.locals.last_mut() {
                local.gty = param_gtype;
            }
            next_slot += size;
        }
        self.max_locals = next_slot;
        if next_slot > 0 {
            self.mark_defined_range(0, next_slot);
        }
        if let Some(accessor) = self.method.accessor.clone() {
            self.emit_accessor(&accessor);
        } else if let Some(bridge) = self.method.bridge.clone() {
            self.emit_bridge(&bridge);
        } else if self.method.enum_synthetic != 0 {
            self.emit_enum_synthetic(self.method.enum_synthetic);
        } else if self.method.is_constructor {
            self.emit_constructor();
        } else if self.method.name == "<clinit>" {
            self.emit_clinit();
        } else if let Some(body) = &self.method.body {
            self.emit_block_contents(body);
            if self.reachable && self.method.return_ty == JType::Void {
                self.set_line(self.method.closing_line);
                self.emit_op(0xb1);
                self.reachable = false;
            }
        } else if self.method.return_ty == JType::Void {
            // Abstract/no-body methods should not be compiled.
        }
        self.end_all_locals();
    }
    pub(crate) fn enum_values_field_name(&self) -> String {
        self.class
            .fields
            .iter()
            .find(|field| {
                field.flags & sprocket_semantic::model::ACC_SYNTHETIC != 0
                    && field.name.starts_with("$VALUES")
            })
            .map_or_else(|| "$VALUES".into(), |field| field.name.clone())
    }
    pub(crate) fn emit_enum_synthetic(&mut self, kind: u8) {
        let class_name = self.class.internal_name.clone();
        let array_descriptor = format!("[L{class_name};");
        let values_field = self.enum_values_field_name();
        self.set_line(self.class.start_line);
        match kind {
            1 => {
                let field = self
                    .pool
                    .fieldref(&class_name, &values_field, &array_descriptor);
                self.emit_u2(0xb2, field);
                self.push_stack(VType::Object(array_descriptor.clone()));
                let clone = self
                    .pool
                    .methodref(&array_descriptor, "clone", "()Ljava/lang/Object;");
                self.pop_stack();
                self.emit_u2(0xb6, clone);
                self.push_stack(VType::Object("java/lang/Object".into()));
                let class_index = self.pool.class(&array_descriptor);
                self.pop_stack();
                self.emit_u2(0xc0, class_index);
                self.push_stack(VType::Object(array_descriptor.clone()));
                self.emit_op(0xb0);
                self.reachable = false;
            }
            2 => {
                let class_index = self.pool.class(&class_name);
                self.emit_ldc(class_index);
                self.push_stack(VType::Object("java/lang/Class".into()));
                let string_ty = JType::Object("java/lang/String".into());
                self.emit_load(&string_ty, 0);
                let method = self.pool.methodref(
                    "java/lang/Enum",
                    "valueOf",
                    "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
                );
                self.pop_stack();
                self.pop_stack();
                self.emit_u2(0xb8, method);
                self.push_stack(VType::Object("java/lang/Enum".into()));
                self.pop_stack();
                let class_index = self.pool.class(&class_name);
                self.emit_u2(0xc0, class_index);
                self.push_stack(VType::Object(class_name.clone()));
                self.emit_op(0xb0);
                self.reachable = false;
            }
            _ => {
                let count = self.class.enum_constants.len();
                self.emit_int(count as i32);
                self.pop_stack();
                let class_index = self.pool.class(&class_name);
                self.emit_u2(0xbd, class_index);
                self.push_stack(VType::Object(array_descriptor.clone()));
                for (ordinal, constant) in self.class.enum_constants.iter().enumerate() {
                    self.emit_op(0x59);
                    self.push_stack(VType::Object(array_descriptor.clone()));
                    self.emit_int(ordinal as i32);
                    let descriptor = format!("L{class_name};");
                    let field = self.pool.fieldref(&class_name, &constant.name, &descriptor);
                    self.emit_u2(0xb2, field);
                    self.push_stack(VType::Object(class_name.clone()));
                    self.pop_stack();
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(0x53);
                }
                self.emit_op(0xb0);
                self.reachable = false;
            }
        }
    }
}
