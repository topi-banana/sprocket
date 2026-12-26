use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_accessor(&mut self, accessor: &AccessorInfo) {
        self.set_line(self.class.line);
        let receiver_ty = JType::Object(accessor.acc_owner.clone());
        let receiver_vtype = VType::from_jtype(&receiver_ty);
        let field_vtype = VType::from_jtype(&accessor.member_ty);
        match &accessor.kind {
            AccessorKind::FieldGet => {
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_u2(0xb2, field);
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype);
                    self.pop_stack();
                    self.emit_u2(0xb4, field);
                }
                self.push_stack(field_vtype);
                self.pop_stack();
                self.emit_op(return_opcode(&accessor.member_ty));
            }
            AccessorKind::FieldAssign => {
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_load(&accessor.member_ty, 0);
                    let value = self.pop_stack();
                    self.push_stack(value.clone());
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5c
                    } else {
                        0x59
                    });
                    self.emit_u2(0xb3, field);
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype);
                    self.emit_load(&accessor.member_ty, 1);
                    let value = self.pop_stack();
                    let receiver = self.pop_stack();
                    self.push_stack(value.clone());
                    self.push_stack(receiver);
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5d
                    } else {
                        0x5a
                    });
                    self.emit_u2(0xb5, field);
                    self.pop_stack();
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                }
                self.emit_op(return_opcode(&accessor.member_ty));
            }
            AccessorKind::FieldBinary(op) => {
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_u2(0xb2, field);
                    self.push_stack(field_vtype.clone());
                    self.pop_stack();
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype.clone());
                    self.emit_op(0x59);
                    self.push_stack(receiver_vtype);
                    self.pop_stack();
                    self.emit_u2(0xb4, field);
                    self.push_stack(field_vtype.clone());
                }
                let rhs_ty = if accessor.member_static {
                    self.method
                        .params
                        .first()
                        .map(|param| param.ty.clone())
                        .unwrap_or_else(|| accessor.member_ty.clone())
                } else {
                    self.method
                        .params
                        .get(1)
                        .map(|param| param.ty.clone())
                        .unwrap_or_else(|| accessor.member_ty.clone())
                };
                self.emit_load(&rhs_ty, usize::from(!accessor.member_static) as u16);
                let bin = assign_to_binop(*op);
                let promoted = if accessor.member_ty.is_int_like() {
                    JType::Int
                } else {
                    accessor.member_ty.clone()
                };
                self.emit_binary_opcode_for_type(bin, &promoted);
                self.convert_stack(&promoted, &accessor.member_ty);
                let value = self.pop_stack();
                if accessor.member_static {
                    self.push_stack(value.clone());
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5c
                    } else {
                        0x59
                    });
                    self.emit_u2(0xb3, field);
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                } else {
                    let receiver = self.pop_stack();
                    self.push_stack(value.clone());
                    self.push_stack(receiver);
                    self.push_stack(value.clone());
                    self.emit_op(if accessor.member_ty.is_wide() {
                        0x5d
                    } else {
                        0x5a
                    });
                    self.emit_u2(0xb5, field);
                    self.pop_stack();
                    self.pop_stack();
                    self.push_stack(value);
                    self.pop_stack();
                }
                self.emit_op(return_opcode(&accessor.member_ty));
            }
            AccessorKind::FieldIncDec(op) => {
                let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
                let delta = if matches!(op, UnaryOp::PreDec | UnaryOp::PostDec) {
                    -1
                } else {
                    1
                };
                let field = self.pool.fieldref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                if accessor.member_static {
                    self.emit_u2(0xb2, field);
                    self.push_stack(field_vtype.clone());
                    if is_post {
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5a
                        } else {
                            0x59
                        });
                        self.push_stack(field_vtype.clone());
                    }
                    self.emit_inc_dec_value(&accessor.member_ty, delta);
                    if !is_post {
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5a
                        } else {
                            0x59
                        });
                        self.push_stack(field_vtype.clone());
                    }
                    self.emit_u2(0xb3, field);
                    self.pop_stack();
                    self.push_stack(field_vtype);
                    self.pop_stack();
                    self.emit_op(return_opcode(&accessor.member_ty));
                } else {
                    self.emit_op(0x2a);
                    self.push_stack(receiver_vtype.clone());
                    self.emit_op(0x59);
                    self.push_stack(receiver_vtype.clone());
                    if is_post {
                        self.emit_u2(0xb4, field);
                        self.pop_stack();
                        self.push_stack(field_vtype.clone());
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5b
                        } else {
                            0x5a
                        });
                        // stack: [old, recv, old]
                        let old = self.pop_stack();
                        let recv = self.pop_stack();
                        let _first = self.pop_stack();
                        self.push_stack(old.clone());
                        self.push_stack(recv);
                        self.push_stack(old);
                        self.emit_inc_dec_value(&accessor.member_ty, delta);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, field);
                        self.push_stack(field_vtype);
                        self.pop_stack();
                        self.emit_op(return_opcode(&accessor.member_ty));
                    } else {
                        self.emit_u2(0xb4, field);
                        self.pop_stack();
                        self.push_stack(field_vtype.clone());
                        self.emit_inc_dec_value(&accessor.member_ty, delta);
                        self.emit_op(if accessor.member_ty.is_wide() {
                            0x5b
                        } else {
                            0x5a
                        });
                        let new = self.pop_stack();
                        let recv = self.pop_stack();
                        self.push_stack(new.clone());
                        self.push_stack(recv);
                        self.push_stack(new);
                        self.pop_stack();
                        self.pop_stack();
                        self.emit_u2(0xb5, field);
                        self.emit_op(return_opcode(&accessor.member_ty));
                    }
                }
            }
            AccessorKind::MethodCall => {
                let param_types: Vec<JType> = self
                    .method
                    .params
                    .iter()
                    .map(|param| param.ty.clone())
                    .collect();
                let mut slot = 0u16;
                for ty in &param_types {
                    self.emit_load(ty, slot);
                    slot += ty.slots();
                }
                for _ in 0..param_types.len() {
                    self.pop_stack();
                }
                let method = self.pool.methodref(
                    &accessor.member_owner,
                    &accessor.member_name,
                    &accessor.member_desc,
                );
                self.emit_u2(if accessor.member_static { 0xb8 } else { 0xb7 }, method);
                if accessor.member_ty != JType::Void {
                    self.push_stack(VType::from_jtype(&accessor.member_ty));
                    self.pop_stack();
                    self.emit_op(return_opcode(&accessor.member_ty));
                } else {
                    self.emit_op(0xb1);
                }
            }
        }
        self.reachable = false;
    }
}
