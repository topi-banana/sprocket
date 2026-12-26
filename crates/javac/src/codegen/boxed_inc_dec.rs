use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_inc_dec_value(&mut self, ty: &JType, delta: i32) {
        let bin = if delta < 0 { BinOp::Sub } else { BinOp::Add };
        match ty {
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
            JType::Byte | JType::Short | JType::Char | JType::Int => {
                self.emit_int(1);
                self.emit_binary_opcode_for_type(bin, &JType::Int);
                if *ty != JType::Int {
                    self.emit_cast_conversion(&JType::Int, ty);
                }
            }
            _ => {
                self.emit_int(delta);
                self.emit_binary_opcode_for_type(bin, ty);
            }
        }
    }
    pub(crate) fn emit_boxed_value_inc(&mut self, wrapper_ty: &JType, delta: i32) {
        let Some(prim) = unboxed_type(wrapper_ty) else {
            return;
        };
        self.convert_stack(wrapper_ty, &prim);
        match prim {
            JType::Byte | JType::Short | JType::Char | JType::Int => {
                self.convert_stack(&prim, &JType::Int);
                self.emit_int(1);
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Int,
                );
                if prim != JType::Int {
                    self.emit_cast_conversion(&JType::Int, &prim);
                }
            }
            JType::Long => {
                self.emit_long(1);
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Long,
                );
            }
            JType::Float => {
                self.emit_float(1.0f32.to_bits());
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Float,
                );
            }
            JType::Double => {
                self.emit_double(1.0f64.to_bits());
                self.emit_binary_opcode_for_type(
                    if delta < 0 { BinOp::Sub } else { BinOp::Add },
                    &JType::Double,
                );
            }
            _ => {}
        }
        if let JType::Object(wrapper) = wrapper_ty {
            let descriptor = format!("({})L{wrapper};", prim.descriptor());
            let value_of = self.pool.methodref(wrapper, "valueOf", &descriptor);
            self.pop_stack();
            self.emit_u2(0xb8, value_of);
            self.push_stack(VType::Object(wrapper.clone()));
        }
    }
    pub(crate) fn emit_qualified_super_boxed_post_inc(
        &mut self,
        receiver: &Expr,
        accessors: &[crate::program::QualifiedSuperAccessor],
        semantic_ty: &JType,
        delta: i32,
        void_context: bool,
    ) -> JType {
        let get1 = &accessors[0];
        let set = &accessors[1];
        let get2 = &accessors[2];
        self.push_scope();
        let temp_slot = self.allocate_slot(semantic_ty.slots());
        let start = self.code.len() as u32;
        self.declare_local("", semantic_ty.clone(), temp_slot, start);
        // old = get1()
        if get1.has_receiver {
            self.emit_expr(receiver);
        }
        let methodref = self
            .pool
            .methodref(&get1.acc_owner, &get1.name, &get1.descriptor);
        if get1.has_receiver {
            self.pop_stack();
        }
        self.emit_u2(0xb8, methodref);
        self.push_stack(VType::from_jtype(&get1.return_ty));
        if get1.return_ty != *semantic_ty {
            self.convert_stack_line(&get1.return_ty, semantic_ty, Some(receiver.line()));
        }
        self.emit_store(semantic_ty, temp_slot);
        // receiver for setter evaluated before the RHS read
        if set.has_receiver {
            self.emit_expr(receiver);
        }
        if get2.has_receiver {
            self.emit_expr(receiver);
        }
        let methodref = self
            .pool
            .methodref(&get2.acc_owner, &get2.name, &get2.descriptor);
        if get2.has_receiver {
            self.pop_stack();
        }
        self.emit_u2(0xb8, methodref);
        self.push_stack(VType::from_jtype(&get2.return_ty));
        if get2.return_ty != *semantic_ty {
            self.convert_stack_line(&get2.return_ty, semantic_ty, Some(receiver.line()));
        }
        self.emit_boxed_value_inc(semantic_ty, delta);
        let value_param = set
            .params
            .last()
            .cloned()
            .unwrap_or_else(|| set.return_ty.clone());
        if value_param != *semantic_ty && !self.program.is_assignable(semantic_ty, &value_param) {
            self.convert_stack_line(semantic_ty, &value_param, Some(receiver.line()));
        }
        let methodref = self
            .pool
            .methodref(&set.acc_owner, &set.name, &set.descriptor);
        let pop_count = usize::from(set.has_receiver) + 1;
        for _ in 0..pop_count {
            self.pop_stack();
        }
        self.emit_u2(0xb8, methodref);
        self.push_stack(VType::from_jtype(&set.return_ty));
        self.pop_stack();
        if set.return_ty.is_wide() {
            self.emit_op(0x58);
        } else {
            self.emit_op(0x57);
        }
        self.emit_load(semantic_ty, temp_slot);
        if void_context {
            if semantic_ty.is_wide() {
                self.emit_op(0x58);
            } else {
                self.emit_op(0x57);
            }
            self.pop_stack();
        }
        self.pop_scope();
        semantic_ty.clone()
    }
    pub(crate) fn emit_boxed_local_inc_dec(
        &mut self,
        slot: u16,
        ty: &JType,
        delta: i32,
        is_post: bool,
        void_context: bool,
    ) -> JType {
        if is_post {
            let temp_slot = self.allocate_slot(ty.slots());
            self.push_scope();
            let start = self.code.len() as u32;
            self.declare_local("", ty.clone(), temp_slot, start);
            self.emit_load(ty, slot);
            self.emit_store(ty, temp_slot);
            self.emit_load(ty, slot);
            self.emit_boxed_value_inc(ty, delta);
            self.emit_store(ty, slot);
            self.emit_load(ty, temp_slot);
            if void_context {
                self.pop_stack();
                self.emit_op(0x57);
            }
            self.pop_scope();
            return ty.clone();
        }
        self.emit_load(ty, slot);
        self.emit_boxed_value_inc(ty, delta);
        if !void_context {
            self.stack_dup_value(false);
        }
        self.emit_store(ty, slot);
        ty.clone()
    }
    pub(crate) fn is_simple_field_receiver(receiver: &Expr) -> bool {
        matches!(
            receiver,
            Expr::This(_) | Expr::Super(_) | Expr::QualifiedThis(..) | Expr::QualifiedSuper(..)
        )
    }
    pub(crate) fn emit_field_receiver(
        &mut self,
        field: &FieldInfo,
        receiver: Option<&Expr>,
    ) -> String {
        let owner = receiver.map_or_else(
            || self.class.internal_name.clone(),
            |recv| self.field_site_owner(recv, field),
        );
        if let Some(recv_expr) = receiver {
            self.emit_expr_typed(recv_expr);
        } else {
            self.emit_op(0x2a);
            self.push_stack(self.current_this_vtype());
        }
        owner
    }
}
