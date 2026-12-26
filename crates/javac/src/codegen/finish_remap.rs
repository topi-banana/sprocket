use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn finish_apply_removals(
        &mut self,
        code_len: u32,
        fixup_targets: &[u32],
        removals: &[u32],
    ) {
        if !removals.is_empty() {
            let remap = |pc: u32, removals: &[u32]| -> u32 {
                let before = removals.iter().filter(|&&r| r < pc).count() as u32;
                pc - before * 3
            };
            let mut new_code = Vec::with_capacity(self.code.len());
            let mut cursor = 0usize;
            for &r in removals {
                let r = r as usize;
                new_code.extend_from_slice(&self.code[cursor..r]);
                cursor = r + 3;
            }
            new_code.extend_from_slice(&self.code[cursor..]);
            self.code = new_code;
            for label in &mut self.labels {
                if let Some(offset) = label.offset.as_mut() {
                    *offset = remap(*offset, removals);
                }
            }
            let mut kept_fixups = Vec::new();
            for (index, mut fixup) in core::mem::take(&mut self.fixups).into_iter().enumerate() {
                if removals.contains(&fixup.branch_pc) {
                    continue;
                }
                fixup.branch_pc = remap(fixup.branch_pc, removals);
                fixup.position = remap(fixup.position as u32, removals) as usize;
                let target = remap(fixup_targets[index], removals);
                let offset = (target as i32 - fixup.branch_pc as i32) as i16;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position] = bytes[0];
                self.code[fixup.position + 1] = bytes[1];
                kept_fixups.push(fixup);
            }
            self.fixups = kept_fixups;
            for fixup in &mut self.switch_fixups {
                fixup.switch_pc = remap(fixup.switch_pc, removals);
                fixup.position = remap(fixup.position as u32, removals) as usize;
                let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
                let offset = target - fixup.switch_pc as i32;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position..fixup.position + 4].copy_from_slice(&bytes);
            }
            let mut remapped_lines: Vec<(u32, u32)> = Vec::new();
            for (pc, line) in core::mem::take(&mut self.lines) {
                let pc = remap(pc, removals);
                if remapped_lines
                    .last()
                    .is_some_and(|(old_pc, _)| *old_pc == pc)
                {
                    remapped_lines.pop();
                }
                if remapped_lines.last().map(|(_, old_line)| *old_line) != Some(line) {
                    remapped_lines.push((pc, line));
                }
            }
            self.lines = remapped_lines;
            for local in &mut self.locals {
                local.start = remap(local.start, removals);
                if let Some(end) = local.end.as_mut() {
                    *end = remap(*end, removals);
                }
            }
            for handler in &mut self.pending_handlers {
                handler.start = remap(handler.start, removals);
                handler.end = remap(handler.end, removals);
            }
        } else {
            for (index, fixup) in self.fixups.iter_mut().enumerate() {
                let target = fixup_targets[index] as i32;
                let offset = (target - fixup.branch_pc as i32) as i16;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position] = bytes[0];
                self.code[fixup.position + 1] = bytes[1];
            }
            for fixup in &mut self.switch_fixups {
                let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
                let offset = target - fixup.switch_pc as i32;
                let bytes = offset.to_be_bytes();
                self.code[fixup.position..fixup.position + 4].copy_from_slice(&bytes);
            }
        }
        if !removals.is_empty() {
            let remap_uninit = |pc: u16| -> u16 {
                let removed_before = removals.iter().filter(|&&r| r < u32::from(pc)).count() as u16;
                pc.saturating_sub(removed_before * 3)
            };
            for label in &mut self.labels {
                for stack in [label.frame_stack.as_mut(), label.expected_stack.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    for ty in stack {
                        if let VType::Uninitialized(pc) = ty {
                            *pc = remap_uninit(*pc);
                        }
                    }
                }
            }
        }
    }
}
