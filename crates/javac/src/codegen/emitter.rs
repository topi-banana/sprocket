use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn set_line(&mut self, line: u32) {
        self.pending_line = Some(line);
    }

    pub(crate) fn flush_line(&mut self) {
        if let Some(line) = self.pending_line.take() {
            let pc = self.code.len() as u32;
            if self
                .lines
                .last()
                .is_some_and(|(entry_pc, _)| *entry_pc == pc)
            {
                self.lines.pop();
                self.last_line = self.lines.last().map(|(_, entry_line)| *entry_line);
            }
            if self.last_line != Some(line) {
                self.lines.push((pc, line));
                self.last_line = Some(line);
            }
        }
    }

    pub(crate) fn emit_op(&mut self, opcode: u8) {
        self.chain_fixed = false;
        self.flush_line();
        let pc = self.code.len() as u32;
        self.code.push(opcode);
        if matches!(opcode, 0xac..=0xb1 | 0xbf) {
            self.terminators.push(pc);
        }
    }

    pub(crate) fn emit_u1(&mut self, opcode: u8, arg: u8) {
        self.chain_fixed = false;
        self.flush_line();
        self.code.push(opcode);
        self.code.push(arg);
    }

    pub(crate) fn emit_u2(&mut self, opcode: u8, arg: u16) {
        self.chain_fixed = false;
        self.flush_line();
        self.code.push(opcode);
        self.code.extend_from_slice(&arg.to_be_bytes());
    }

    pub(crate) fn emit_ldc(&mut self, index: u16) {
        self.chain_fixed = false;
        if index <= u8::MAX as u16 {
            self.emit_u1(0x12, index as u8);
        } else {
            self.emit_u2(0x13, index);
        }
    }

    pub(crate) fn push_stack(&mut self, ty: VType) {
        self.stack_height += ty.slots();
        if self.stack_height > self.max_stack {
            self.max_stack = self.stack_height;
        }
        self.stack.push(ty);
    }

    pub(crate) fn pop_stack(&mut self) -> VType {
        let ty = self.stack.pop().unwrap_or(VType::Top);
        self.stack_height = self.stack_height.saturating_sub(ty.slots());
        ty
    }

    pub(crate) fn sync_stack_height(&mut self) {
        self.stack_height = self.stack.iter().map(VType::slots).sum();
        if self.stack_height > self.max_stack {
            self.max_stack = self.stack_height;
        }
    }

    pub(crate) fn new_label(&mut self) -> usize {
        let id = self.labels.len();
        self.labels.push(LabelInfo {
            offset: None,
            frame_stack: None,
            expected_stack: None,
            frame_defined: None,
            expected_defined: None,
            referenced: false,
            frame_needed: false,
        });
        id
    }

    pub(crate) fn mark_frame_needed(&mut self, label: usize) {
        self.labels[label].frame_needed = true;
    }

    pub(crate) fn mark_defined_range(&mut self, slot: u16, size: u16) {
        let end = slot as usize + size as usize;
        if self.defined.len() < end {
            self.defined.resize(end, false);
        }
        for defined in self.defined.iter_mut().take(end).skip(slot as usize) {
            *defined = true;
        }
    }

    pub(crate) fn clear_defined_range(&mut self, slot: u16, size: u16) {
        let end = slot as usize + size as usize;
        for index in slot as usize..end.min(self.defined.len()) {
            self.defined[index] = false;
        }
    }

    pub(crate) fn merge_defined(left: &[bool], right: &[bool]) -> Vec<bool> {
        let len = left.len().max(right.len());
        (0..len)
            .map(|index| {
                left.get(index).copied().unwrap_or(false)
                    && right.get(index).copied().unwrap_or(false)
            })
            .collect()
    }
}
