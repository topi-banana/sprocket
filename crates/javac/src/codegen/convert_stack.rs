use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn convert_stack_line(&mut self, from: &JType, to: &JType, line: Option<u32>) {
        if from == to || from == &JType::Void || to == &JType::Void {
            if from.is_int_like() && to.is_int_like() {
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Int;
                }
            }
            return;
        }
        if from.is_int_like() && to.is_int_like() {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Int;
            }
            return;
        }
        let wrapper = match from {
            JType::Boolean => Some("java/lang/Boolean"),
            JType::Byte => Some("java/lang/Byte"),
            JType::Short => Some("java/lang/Short"),
            JType::Char => Some("java/lang/Character"),
            JType::Int => Some("java/lang/Integer"),
            JType::Long => Some("java/lang/Long"),
            JType::Float => Some("java/lang/Float"),
            JType::Double => Some("java/lang/Double"),
            _ => None,
        };
        if let (Some(source_wrapper), JType::Object(target_name)) = (wrapper, to) {
            let (wrapper_name, target_prim) = match unboxed_type(to) {
                Some(target_prim) => (target_name.as_str(), target_prim),
                None => (source_wrapper, from.clone()),
            };
            if *from != target_prim {
                self.emit_cast_conversion(from, &target_prim);
            }
            self.emit_box_to_wrapper(wrapper_name, &target_prim, line.unwrap_or(0));
            return;
        }
        if from.is_reference() && !to.is_reference() && *to != JType::Void {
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
                if let Some(line) = line {
                    self.set_line(line);
                }
                self.emit_u2(0xb6, methodref);
                self.push_stack(VType::from_jtype(&source_prim));
                if source_prim != *to {
                    self.convert_stack(&source_prim, to);
                }
                return;
            }
            let wrapper_name = match to {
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
            let primitive = unboxed_type(&JType::Object(wrapper_name.to_string()))
                .unwrap_or_else(|| to.clone());
            let class_index = self.pool.class(wrapper_name);
            self.emit_u2(0xc0, class_index);
            if let Some(top) = self.stack.last_mut() {
                *top = VType::Object(wrapper_name.to_string());
            }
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
            let methodref = self.pool.methodref(wrapper_name, method, descriptor);
            self.pop_stack();
            if let Some(line) = line {
                self.set_line(line);
            }
            self.emit_u2(0xb6, methodref);
            self.push_stack(VType::from_jtype(&primitive));
            if primitive != *to {
                self.convert_stack(&primitive, to);
            }
            return;
        }
        if from.is_reference()
            && to.is_reference()
            && from != to
            && !self.program.is_assignable(from, to)
        {
            let target_descriptor = to.descriptor();
            let target_name = match to {
                JType::Object(name) => name.as_str(),
                _ => target_descriptor.as_str(),
            };
            let class_index = self.pool.class(target_name);
            self.emit_u2(0xc0, class_index);
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
            return;
        }
        let opcode = match (from, to) {
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Long,
            ) => Some(0x85),
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Float,
            ) => Some(0x86),
            (
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
                JType::Double,
            ) => Some(0x87),
            (
                JType::Long,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x88),
            (JType::Long, JType::Float) => Some(0x89),
            (JType::Long, JType::Double) => Some(0x8a),
            (
                JType::Float,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x8b),
            (JType::Float, JType::Long) => Some(0x8c),
            (JType::Float, JType::Double) => Some(0x8d),
            (
                JType::Double,
                JType::Byte | JType::Short | JType::Char | JType::Int | JType::Boolean,
            ) => Some(0x8e),
            (JType::Double, JType::Long) => Some(0x8f),
            (JType::Double, JType::Float) => Some(0x90),
            _ => None,
        };
        if let Some(opcode) = opcode {
            self.emit_op(opcode);
            self.pop_stack();
            self.push_stack(VType::from_jtype(to));
        } else if from.is_int_like() {
            if let Some(top) = self.stack.last_mut() {
                *top = VType::from_jtype(to);
            }
        }
    }
}
