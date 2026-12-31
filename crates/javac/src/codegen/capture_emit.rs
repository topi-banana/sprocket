use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_captured_prologue(&mut self, line: u32) {
        if self.class.captured_vars.is_empty() {
            return;
        }
        let caps = self.class.captured_vars.clone();
        let base_index = self.method.params.len().saturating_sub(caps.len());
        let mut slot = if self.method.flags & ACC_STATIC != 0 {
            0
        } else {
            1
        };
        for param in &self.method.params[..base_index] {
            slot += param.ty.slots();
        }
        for cap in &caps {
            self.set_line(line);
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            self.emit_load(&cap.ty, slot);
            self.pop_stack();
            self.pop_stack();
            let index =
                self.pool
                    .fieldref(&self.class.internal_name, &cap.field, &cap.ty.descriptor());
            self.emit_u2(0xb5, index);
            slot += cap.ty.slots();
        }
    }
    pub(crate) fn constructor_capture_param_slot(&self, origin: &str) -> Option<(u16, JType)> {
        let caps = &self.class.captured_vars;
        let index = caps.iter().position(|cap| cap.origin == origin)?;
        let base_index = self.method.params.len().saturating_sub(caps.len());
        let mut slot = if self.method.flags & ACC_STATIC != 0 {
            0
        } else {
            1
        };
        for param in &self.method.params[..base_index] {
            slot += param.ty.slots();
        }
        for (position, cap) in caps.iter().enumerate() {
            if position == index {
                return Some((slot, cap.ty.clone()));
            }
            slot += cap.ty.slots();
        }
        None
    }
    pub(crate) fn emit_outer_prologue(&mut self, line: u32) {
        let Some(outer) = self.class.outer.clone() else {
            return;
        };
        let Some(outer_field) = self.class.outer_field.clone() else {
            return;
        };
        self.set_line(line);
        if self.class.needs_outer_field {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
        }
        let outer_ty = JType::Object(outer.clone());
        self.emit_load(&outer_ty, 1);
        self.emit_op(0x59);
        if let Some(top) = self.stack.last() {
            self.push_stack(top.clone());
        }
        let require = self.pool.methodref(
            "java/util/Objects",
            "requireNonNull",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
        );
        self.pop_stack();
        self.emit_u2(0xb8, require);
        self.push_stack(VType::Object("java/lang/Object".into()));
        self.pop_stack();
        self.emit_op(0x57);
        if self.class.needs_outer_field {
            let descriptor = format!("L{outer};");
            let field_index =
                self.pool
                    .fieldref(&self.class.internal_name, &outer_field, &descriptor);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb5, field_index);
        } else {
            self.pop_stack();
            self.emit_op(0x57);
        }
    }
    pub(crate) fn emit_load_this_at_chain(&mut self, chain: &[String]) -> Option<()> {
        let mut current = self.class.internal_name.clone();
        let mut start = 0usize;
        if self.method.is_constructor
            && !self.in_instance_init
            && let Some(first) = chain.first()
        {
            let ty = JType::Object(first.clone());
            self.emit_load(&ty, 1);
            current = first.clone();
            start = 1;
        } else {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
        }
        for target in &chain[start..] {
            let class = self.program.class_by_internal(&current)?;
            let field_name = class.outer_field.clone()?;
            let descriptor = format!("L{target};");
            let index = self.pool.fieldref(&current, &field_name, &descriptor);
            self.pop_stack();
            self.emit_u2(0xb4, index);
            self.push_stack(VType::Object(target.clone()));
            current = target.clone();
        }
        Some(())
    }
    pub(crate) fn qualified_super_parts(&self, target_name: &str) -> Option<(String, String)> {
        let target = self.class_internal_for_name(target_name)?;
        if let Some(class) = self.program.class_by_internal(&target) {
            let lookup = if class.flags & sprocket_semantic::model::ACC_INTERFACE != 0 {
                target.clone()
            } else {
                class.super_name.clone()
            };
            return Some((target, lookup));
        }
        if let Some(info) = sprocket_jdk::class_info(&target) {
            let lookup = if info.is_interface {
                target.clone()
            } else {
                info.super_name.to_string()
            };
            return Some((target, lookup));
        }
        None
    }
    pub(crate) fn is_enclosing_class(&self, target: &str) -> bool {
        let mut current = self.class.outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            if name == target {
                return true;
            }
            current = self
                .program
                .class_by_internal(&name)
                .and_then(|class| class.outer.clone());
        }
        false
    }
    pub(crate) fn emit_enclosing_instance(&mut self, target_outer: &str) -> bool {
        if self.class.internal_name == target_outer {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
            return true;
        }
        let mut current = self.class.internal_name.clone();
        let mut chain = Vec::new();
        let mut guard = 0;
        let mut found = false;
        while guard < 32 {
            guard += 1;
            let Some(class) = self.program.class_by_internal(&current).cloned() else {
                break;
            };
            if class.outer_field.is_none() {
                break;
            }
            let Some(outer) = class.outer.clone() else {
                break;
            };
            chain.push(outer.clone());
            if outer == target_outer
                || self.program.is_assignable(
                    &JType::Object(outer.clone()),
                    &JType::Object(target_outer.to_string()),
                )
            {
                found = true;
                break;
            }
            current = outer;
        }
        if !found {
            return false;
        }
        self.emit_load_this_at_chain(&chain).is_some()
    }
}
