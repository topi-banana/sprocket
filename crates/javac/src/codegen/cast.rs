use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_cast_conversion(&mut self, from: &JType, to: &JType) {
        if from == to {
            return;
        }
        if from.is_int_like() && to.is_int_like() {
            let opcode = match to {
                JType::Byte => Some(0x91),
                JType::Char => Some(0x92),
                JType::Short => Some(0x93),
                _ => None,
            };
            if let Some(opcode) = opcode {
                self.emit_op(opcode);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        if from.is_int_like() && matches!(to, JType::Long | JType::Float | JType::Double) {
            self.convert_stack(from, to);
            return;
        }
        if matches!(
            from,
            JType::Boolean
                | JType::Byte
                | JType::Short
                | JType::Char
                | JType::Int
                | JType::Long
                | JType::Float
                | JType::Double
        ) && to.is_reference()
        {
            self.convert_stack(from, to);
            return;
        }
        if to.is_int_like() && matches!(from, JType::Long | JType::Float | JType::Double) {
            let opcode = match from {
                JType::Long => 0x88,
                JType::Float => 0x8b,
                JType::Double => 0x8e,
                _ => return,
            };
            self.emit_op(opcode);
            self.pop_stack();
            self.push_stack(VType::Int);
            if matches!(to, JType::Byte | JType::Char | JType::Short) {
                let opcode = match to {
                    JType::Byte => 0x91,
                    JType::Char => 0x92,
                    JType::Short => 0x93,
                    _ => 0,
                };
                self.emit_op(opcode);
            }
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        if matches!(from, JType::Long | JType::Float | JType::Double)
            && matches!(to, JType::Long | JType::Float | JType::Double)
        {
            self.convert_stack(from, to);
            return;
        }
        if !to.is_reference() && from.is_reference() && *to != JType::Void {
            if let JType::Object(source_name) = from
                && let Some(source_prim) = unboxed_type(from)
            {
                let (method, descriptor) = match source_prim {
                    JType::Boolean => ("booleanValue", "()Z"),
                    JType::Byte => ("byteValue", "()B"),
                    JType::Short => ("shortValue", "()S"),
                    JType::Char => ("charValue", "()C"),
                    JType::Int => ("intValue", "()I"),
                    JType::Long => ("longValue", "()J"),
                    JType::Float => ("floatValue", "()F"),
                    JType::Double => ("doubleValue", "()D"),
                    _ => return,
                };
                let methodref = self.pool.methodref(source_name, method, descriptor);
                self.pop_stack();
                self.emit_u2(0xb6, methodref);
                self.push_stack(VType::from_jtype(&source_prim));
                if source_prim != *to {
                    self.convert_stack(&source_prim, to);
                }
                return;
            }
            let wrapper = match to {
                JType::Boolean => "java/lang/Boolean",
                JType::Byte => "java/lang/Byte",
                JType::Short => "java/lang/Short",
                JType::Char => "java/lang/Character",
                JType::Int => "java/lang/Integer",
                JType::Long => "java/lang/Long",
                JType::Float => "java/lang/Float",
                JType::Double => "java/lang/Double",
                _ => return,
            };
            let primitive = match to {
                JType::Boolean => JType::Boolean,
                JType::Byte => JType::Byte,
                JType::Short => JType::Short,
                JType::Char => JType::Char,
                JType::Int => JType::Int,
                JType::Long => JType::Long,
                JType::Float => JType::Float,
                JType::Double => JType::Double,
                _ => return,
            };
            let (method, descriptor) = match to {
                JType::Boolean => ("booleanValue", "()Z"),
                JType::Byte => ("byteValue", "()B"),
                JType::Short => ("shortValue", "()S"),
                JType::Char => ("charValue", "()C"),
                JType::Int => ("intValue", "()I"),
                JType::Long => ("longValue", "()J"),
                JType::Float => ("floatValue", "()F"),
                JType::Double => ("doubleValue", "()D"),
                _ => return,
            };
            let class_index = self.pool.class(wrapper);
            self.emit_u2(0xc0, class_index); // checkcast before unboxing
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Object(wrapper.to_string());
            }
            let methodref = self.pool.methodref(wrapper, method, descriptor);
            self.pop_stack();
            self.emit_u2(0xb6, methodref);
            self.push_stack(VType::from_jtype(&primitive));
            if primitive != *to {
                self.convert_stack(&primitive, to);
            }
            return;
        }
        if to.is_reference() && from.is_reference() && from != to {
            if self.program.is_assignable(from, to) {
                return;
            }
            let target_descriptor = to.descriptor();
            let target_name = match to {
                JType::Object(name) => name.as_str(),
                _ => target_descriptor.as_str(),
            };
            let class_index = self.pool.class(target_name);
            self.emit_u2(0xc0, class_index); // checkcast
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
        }
    }
}
