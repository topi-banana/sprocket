use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_field_inc_dec(
        &mut self,
        field: &FieldInfo,
        receiver: Option<&Expr>,
        chain: Option<&[String]>,
        delta: i32,
        is_post: bool,
        void_context: bool,
    ) -> JType {
        let descriptor = field.ty.descriptor();
        let is_static = field.flags & ACC_STATIC != 0;
        let owner = if let Some(recv) = receiver {
            self.field_site_owner(recv, field)
        } else if chain.is_some_and(|chain| !chain.is_empty()) {
            field.owner.clone()
        } else {
            self.class.internal_name.clone()
        };
        if is_static
            && chain.is_none()
            && receiver.is_some_and(|recv| self.receiver_class_name(recv).is_none())
        {
            self.emit_expr_void(receiver.unwrap());
        }
        let index = self.pool.fieldref(&owner, &field.name, &descriptor);
        let semantic_ty = if let Some(recv) = receiver {
            self.semantic_field_type(Some(recv), field)
        } else {
            self.semantic_field_type(None, field)
        };
        let field_vtype = VType::from_jtype(&field.ty);
        let keep_value = !void_context;
        let boxed = semantic_ty.is_reference() && unboxed_type(&semantic_ty).is_some();
        if boxed {
            let spill = !is_static
                && chain.is_none()
                && receiver.is_some_and(|r| !Self::is_simple_field_receiver(r));
            let recv_ty = receiver.map(|r| self.expr_type(r));
            if spill || is_post {
                self.push_scope();
            }
            let recv_slot = if spill {
                let slot = self.allocate_slot(1);
                let start = self.code.len() as u32;
                let ty = recv_ty
                    .clone()
                    .unwrap_or(JType::Object("java/lang/Object".into()));
                self.declare_local("", ty.clone(), slot, start);
                self.emit_expr_as(receiver.unwrap(), &ty);
                self.emit_store(&ty, slot);
                Some(slot)
            } else {
                None
            };
            let load_receiver = |mg: &mut Self| {
                if let Some(slot) = recv_slot {
                    let ty = recv_ty
                        .clone()
                        .unwrap_or(JType::Object("java/lang/Object".into()));
                    mg.emit_load(&ty, slot);
                } else if let Some(chain) = chain {
                    if chain.is_empty() {
                        mg.emit_op(0x2a);
                        mg.push_stack(mg.current_this_vtype());
                    } else {
                        let _ = mg.emit_load_this_at_chain(chain);
                    }
                } else {
                    let _ = mg.emit_field_receiver(field, receiver);
                }
            };
            if is_post {
                let temp_slot = self.allocate_slot(semantic_ty.slots());
                let start = self.code.len() as u32;
                self.declare_local("", semantic_ty.clone(), temp_slot, start);
                if is_static {
                    self.emit_field_read_semantic(true, index, field, &semantic_ty);
                } else {
                    load_receiver(self);
                    self.pop_stack();
                    self.emit_field_read_semantic(false, index, field, &semantic_ty);
                }
                self.emit_store(&semantic_ty, temp_slot);
                if is_static {
                    self.emit_field_read_semantic(true, index, field, &semantic_ty);
                } else {
                    load_receiver(self);
                    load_receiver(self);
                    self.pop_stack();
                    self.emit_field_read_semantic(false, index, field, &semantic_ty);
                }
                self.emit_boxed_value_inc(&semantic_ty, delta);
                self.emit_u2(if is_static { 0xb3 } else { 0xb5 }, index);
                self.pop_stack();
                if !is_static {
                    self.pop_stack();
                }
                self.emit_load(&semantic_ty, temp_slot);
                if void_context {
                    self.pop_stack();
                    self.emit_op(0x57);
                }
                self.pop_scope();
                return semantic_ty.clone();
            }
            if is_static {
                self.emit_field_read_semantic(true, index, field, &semantic_ty);
            } else {
                load_receiver(self);
                load_receiver(self);
                self.pop_stack();
                self.emit_field_read_semantic(false, index, field, &semantic_ty);
            }
            self.emit_boxed_value_inc(&semantic_ty, delta);
            let preserve = keep_value || spill;
            if preserve {
                if is_static {
                    self.stack_dup_value(false);
                } else {
                    self.stack_dup_x1_value(false);
                }
            }
            self.emit_u2(if is_static { 0xb3 } else { 0xb5 }, index);
            self.pop_stack();
            if !is_static {
                self.pop_stack();
            }
            if preserve && void_context {
                self.pop_stack();
                self.emit_op(0x57);
            }
            if spill || is_post {
                self.pop_scope();
            }
            return semantic_ty.clone();
        }
        let old_keep = is_post && keep_value;
        if is_static {
            self.emit_u2(0xb2, index);
            self.push_stack(field_vtype.clone());
            if old_keep {
                self.stack_dup_value(field.ty.is_wide());
            }
            let bin = if delta < 0 { BinOp::Sub } else { BinOp::Add };
            match field.ty {
                JType::Long => {
                    self.emit_long(1);
                    self.emit_binary_opcode_for_type(bin, &JType::Long);
                }
                JType::Float => {
                    self.emit_float(1.0f32.to_bits());
                    self.emit_binary_opcode_for_type(bin, &JType::Float);
                }
                JType::Double => {
                    self.emit_double(1.0f64.to_bits());
                    self.emit_binary_opcode_for_type(bin, &JType::Double);
                }
                JType::Byte | JType::Short | JType::Char => {
                    self.emit_int(1);
                    self.emit_binary_opcode_for_type(bin, &JType::Int);
                    self.emit_cast_conversion(&JType::Int, &field.ty);
                }
                _ => {
                    self.emit_int(1);
                    self.emit_binary_opcode_for_type(bin, &JType::Int);
                }
            }
            if !is_post && keep_value {
                self.stack_dup_value(field.ty.is_wide());
            }
            self.emit_u2(0xb3, index);
            self.pop_stack();
            return field.ty.clone();
        }
        if let Some(chain) = chain {
            if chain.is_empty() {
                self.emit_op(0x2a);
                self.push_stack(self.current_this_vtype());
            } else {
                let _ = self.emit_load_this_at_chain(chain);
            }
        } else {
            let _ = self.emit_field_receiver(field, receiver);
        }
        self.stack_dup_value(false);
        self.pop_stack();
        self.emit_u2(0xb4, index);
        self.push_stack(field_vtype.clone());
        if old_keep {
            self.stack_dup_x1_value(field.ty.is_wide());
        }
        let bin = if delta < 0 { BinOp::Sub } else { BinOp::Add };
        match field.ty {
            JType::Long => {
                self.emit_long(1);
                self.emit_binary_opcode_for_type(bin, &JType::Long);
            }
            JType::Float => {
                self.emit_float(1.0f32.to_bits());
                self.emit_binary_opcode_for_type(bin, &JType::Float);
            }
            JType::Double => {
                self.emit_double(1.0f64.to_bits());
                self.emit_binary_opcode_for_type(bin, &JType::Double);
            }
            JType::Byte | JType::Short | JType::Char => {
                self.emit_int(1);
                self.emit_binary_opcode_for_type(bin, &JType::Int);
                self.emit_cast_conversion(&JType::Int, &field.ty);
            }
            _ => {
                self.emit_int(1);
                self.emit_binary_opcode_for_type(bin, &JType::Int);
            }
        }
        if !is_post && keep_value {
            self.stack_dup_x1_value(field.ty.is_wide());
        }
        self.emit_u2(0xb5, index);
        self.pop_stack();
        self.pop_stack();
        field.ty.clone()
    }
}
