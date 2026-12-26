use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_load(&mut self, ty: &JType, slot: u16) {
        let value_type = VType::from_jtype(ty);
        let opcode = if ty.is_int_like() || ty == &JType::Boolean {
            if slot <= 3 {
                self.emit_op(0x1a + slot as u8);
            } else {
                self.emit_u1(0x15, slot as u8);
            }
            VType::Int
        } else if *ty == JType::Long {
            if slot <= 3 {
                self.emit_op(0x1e + slot as u8);
            } else {
                self.emit_u1(0x16, slot as u8);
            }
            VType::Long
        } else if *ty == JType::Float {
            if slot <= 3 {
                self.emit_op(0x22 + slot as u8);
            } else {
                self.emit_u1(0x17, slot as u8);
            }
            VType::Float
        } else if *ty == JType::Double {
            if slot <= 3 {
                self.emit_op(0x26 + slot as u8);
            } else {
                self.emit_u1(0x18, slot as u8);
            }
            VType::Double
        } else {
            if slot <= 3 {
                self.emit_op(0x2a + slot as u8);
            } else {
                self.emit_u1(0x19, slot as u8);
            }
            VType::Object(
                ty.class_name()
                    .map_or_else(|| ty.descriptor(), ToString::to_string),
            )
        };
        let mut value_type = value_type;
        if slot == 0
            && self.method.is_constructor
            && self.method.flags & ACC_STATIC == 0
            && !self.this_initialized
            && matches!(ty, JType::Object(_))
        {
            value_type = VType::UninitializedThis;
        }
        self.push_stack(if value_type == VType::Null {
            VType::Null
        } else {
            value_type
        });
        let _ = opcode;
    }
    pub(crate) fn emit_store(&mut self, ty: &JType, slot: u16) {
        if ty.is_int_like() || *ty == JType::Boolean {
            if slot <= 3 {
                self.emit_op(0x3b + slot as u8);
            } else {
                self.emit_u1(0x36, slot as u8);
            }
        } else if *ty == JType::Long {
            if slot <= 3 {
                self.emit_op(0x3f + slot as u8);
            } else {
                self.emit_u1(0x37, slot as u8);
            }
        } else if *ty == JType::Float {
            if slot <= 3 {
                self.emit_op(0x43 + slot as u8);
            } else {
                self.emit_u1(0x38, slot as u8);
            }
        } else if *ty == JType::Double {
            if slot <= 3 {
                self.emit_op(0x47 + slot as u8);
            } else {
                self.emit_u1(0x39, slot as u8);
            }
        } else {
            if slot <= 3 {
                self.emit_op(0x4b + slot as u8);
            } else {
                self.emit_u1(0x3a, slot as u8);
            }
        }
        self.mark_defined_range(slot, ty.slots());
        let pc = self.code.len() as u32;
        for local in &mut self.locals {
            if local.start == u32::MAX && local.slot == slot && !local.is_constant {
                local.start = pc;
            }
        }
        self.pop_stack();
    }
    pub(crate) fn convert_stack(&mut self, from: &JType, to: &JType) {
        self.convert_stack_line(from, to, None);
    }
}
