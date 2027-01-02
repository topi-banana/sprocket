use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_bridge(&mut self, bridge: &sprocket_semantic::model::BridgeInfo) {
        self.set_line(self.class.line);
        self.emit_op(0x2a);
        self.push_stack(self.current_this_vtype());
        let mut slot = 1u16;
        for (index, param) in self.method.params.iter().enumerate() {
            self.emit_load(&param.ty, slot);
            slot += param.ty.slots();
            if let Some(target_ty) = bridge.target_params.get(index) {
                if target_ty != &param.ty
                    && target_ty.is_reference()
                    && param.ty.is_reference()
                    && !is_subtype(&param.ty, target_ty, &self.program.classes)
                {
                    let target = match target_ty {
                        JType::Object(name) => name.clone(),
                        other => other.descriptor(),
                    };
                    let class_index = self.pool.class(&target);
                    self.pop_stack();
                    self.emit_u2(0xc0, class_index);
                    self.push_stack(VType::from_jtype(target_ty));
                }
            }
        }
        let is_interface = self.class.flags & sprocket_semantic::model::ACC_INTERFACE != 0;
        let methodref = if is_interface {
            self.pool.interface_methodref(
                &bridge.target_owner,
                &bridge.target_name,
                &bridge.target_desc,
            )
        } else {
            self.pool.methodref(
                &bridge.target_owner,
                &bridge.target_name,
                &bridge.target_desc,
            )
        };
        for _ in 0..=self.method.params.len() {
            self.pop_stack();
        }
        if is_interface {
            self.emit_u2(0xb9, methodref);
            let count = 1u16
                + self
                    .method
                    .params
                    .iter()
                    .map(|param| param.ty.slots())
                    .sum::<u16>();
            self.code.push(count as u8);
            self.code.push(0);
        } else {
            let opcode = if bridge.is_special { 0xb7 } else { 0xb6 };
            self.emit_u2(opcode, methodref);
        }
        if self.method.return_ty != JType::Void {
            self.push_stack(VType::from_jtype(&bridge.target_return_ty));
            if let Some(cast_ty) = &bridge.return_cast {
                let target = match cast_ty {
                    JType::Object(name) => name.clone(),
                    other => other.descriptor(),
                };
                let class_index = self.pool.class(&target);
                self.pop_stack();
                self.emit_u2(0xc0, class_index);
                self.push_stack(VType::from_jtype(cast_ty));
            }
        }
        let return_opcode = return_opcode(&self.method.return_ty);
        self.emit_op(return_opcode);
        self.reachable = false;
    }
    pub(crate) fn emit_resource_close(&mut self, ty: &JType, slot: u16, unique_ref: bool) {
        let mut owner = match ty {
            JType::Object(name) => name.clone(),
            other => other.descriptor(),
        };
        if external_method_info(self.program, &owner, "close", &[], false).is_none()
            && owner != "java/lang/AutoCloseable"
        {
            owner = "java/lang/AutoCloseable".into();
        }
        let interface_owner = self
            .program
            .class_by_internal(&owner)
            .is_some_and(|class| class.flags & sprocket_semantic::model::ACC_INTERFACE != 0)
            || sprocket_jdk::is_interface(&owner);
        self.emit_load(ty, slot);
        self.pop_stack();
        if matches!(ty, JType::Object(_))
            && !self
                .program
                .is_assignable(ty, &JType::Object(owner.clone()))
        {
            let class_index = self.pool.class(&owner);
            self.emit_u2(0xc0, class_index);
            self.push_stack(VType::Object(owner.clone()));
            self.pop_stack();
        }
        if interface_owner {
            let methodref = if unique_ref {
                self.pool.interface_methodref_unique(&owner, "close", "()V")
            } else {
                self.pool.interface_methodref(&owner, "close", "()V")
            };
            self.emit_u2(0xb9, methodref);
            self.code.push(1);
            self.code.push(0);
        } else {
            let methodref = if unique_ref {
                self.pool.methodref_unique(&owner, "close", "()V")
            } else {
                self.pool.methodref(&owner, "close", "()V")
            };
            self.emit_u2(0xb6, methodref);
        }
    }
}
