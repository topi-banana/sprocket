use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_int(&mut self, value: i32) {
        match value {
            -1 => self.emit_op(0x02),
            0..=5 => self.emit_op(0x03 + value as u8),
            -128..=127 => self.emit_u1(0x10, value as i8 as u8),
            -32768..=32767 => self.emit_u2(0x11, value as i16 as u16),
            _ => {
                let index = self.pool.integer(value);
                self.emit_ldc(index);
            }
        }
        self.push_stack(VType::Int);
    }
    pub(crate) fn emit_long(&mut self, value: i64) {
        match value {
            0 => self.emit_op(0x09),
            1 => self.emit_op(0x0a),
            _ => {
                let index = self.pool.long(value);
                self.emit_u2(0x14, index);
            }
        }
        self.push_stack(VType::Long);
    }
    pub(crate) fn emit_float(&mut self, bits: u32) {
        if bits == 0 {
            self.emit_op(0x0b);
        } else if bits == 1.0f32.to_bits() {
            self.emit_op(0x0c);
        } else if bits == 2.0f32.to_bits() {
            self.emit_op(0x0d);
        } else {
            let index = self.pool.float(bits);
            self.emit_ldc(index);
        }
        self.push_stack(VType::Float);
    }
    pub(crate) fn emit_double(&mut self, bits: u64) {
        if bits == 0 {
            self.emit_op(0x0e);
        } else if bits == 1.0f64.to_bits() {
            self.emit_op(0x0f);
        } else {
            let index = self.pool.double(bits);
            self.emit_u2(0x14, index);
        }
        self.push_stack(VType::Double);
    }
}
