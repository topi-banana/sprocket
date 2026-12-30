use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn finish_resolve_gotos(&mut self, code_len: u32) -> (Vec<u32>, Vec<u32>) {
        // Resolve branch targets, following goto chains like javac Code.resolve.
        let resolve_goto_target = |mut target: u32, code: &[u8], code_len: u32| -> u32 {
            let mut guard = 0;
            while target < code.len() as u32 && guard < 64 {
                guard += 1;
                if code[target as usize] != 0xa7 {
                    break;
                }
                let rel = i16::from_be_bytes([code[target as usize + 1], code[target as usize + 2]])
                    as i64;
                let next = target as i64 + rel;
                if next < 0 || next as u32 >= code_len {
                    break;
                }
                target = next as u32;
            }
            target
        };
        // First give every jump its direct label offset so goto chains can
        // be followed using the actual instruction bytes.
        for fixup in &self.fixups {
            let target = self.labels[fixup.label].offset.unwrap_or(code_len) as i32;
            let offset = (target - fixup.branch_pc as i32) as i16;
            let bytes = offset.to_be_bytes();
            self.code[fixup.position] = bytes[0];
            self.code[fixup.position + 1] = bytes[1];
        }
        let chain_gotos: Vec<u32> = self
            .fixups
            .iter()
            .filter(|fixup| {
                (!fixup.no_chain || fixup.try_exit_goto)
                    && (!fixup.break_goto || fixup.switch_break)
                    && self.code.get(fixup.branch_pc as usize).copied() == Some(0xa7)
            })
            .map(|fixup| fixup.branch_pc)
            .collect();
        let resolve_target = |mut target: u32| -> u32 {
            loop {
                if !chain_gotos.contains(&target) {
                    break;
                }
                let next = resolve_goto_target(target, &self.code, code_len);
                if next == target {
                    break;
                }
                target = next;
            }
            target
        };
        let fixup_targets: Vec<u32> = self
            .fixups
            .iter()
            .map(|fixup| {
                let target = self.labels[fixup.label].offset.unwrap_or(code_len);
                if !fixup.no_chain {
                    resolve_target(target)
                } else if target < self.code.len() as u32
                    && self.code.get(target as usize).copied() == Some(0xa7)
                {
                    let target_try_exit = self
                        .fixups
                        .iter()
                        .any(|other| other.branch_pc == target && other.try_exit_goto);
                    if target_try_exit {
                        resolve_target(target)
                    } else if !self
                        .fixups
                        .iter()
                        .any(|other| other.branch_pc == target && other.explicit_no_chain)
                    {
                        let next = resolve_goto_target(target, &self.code, code_len);
                        if next < target { next } else { target }
                    } else {
                        target
                    }
                } else {
                    target
                }
            })
            .collect();
        // Remove gotos to the immediately following instruction, iterating so
        // chains of gotos to the same target collapse like javac's compaction.
        let mut removals: Vec<u32> = Vec::new();
        loop {
            let remap = |pc: u32, removals: &[u32]| -> u32 {
                let before = removals.iter().filter(|&&r| r < pc).count() as u32;
                pc - before * 3
            };
            let mut changed = false;
            for (index, fixup) in self.fixups.iter().enumerate() {
                if self.code.get(fixup.branch_pc as usize).copied() != Some(0xa7)
                    || removals.contains(&fixup.branch_pc)
                {
                    continue;
                }
                let new_pc = remap(fixup.branch_pc, &removals);
                let new_target = remap(fixup_targets[index], &removals);
                if new_target == new_pc + 3 {
                    if self
                        .switch_fixups
                        .iter()
                        .any(|switch| switch.switch_pc > fixup.branch_pc)
                    {
                        continue;
                    }
                    let is_switch_target = self.switch_fixups.iter().any(|switch| {
                        self.labels[switch.label]
                            .offset
                            .map(|offset| remap(offset, &removals))
                            == Some(new_target)
                    });
                    if is_switch_target {
                        continue;
                    }
                    let shared_branch = fixup.break_goto
                        && self.fixups.iter().enumerate().any(|(other_index, other)| {
                            other_index != index
                                && self.code.get(other.branch_pc as usize).copied() != Some(0xa7)
                                && fixup_targets[other_index] == fixup_targets[index]
                        });
                    if shared_branch {
                        continue;
                    }
                    removals.push(fixup.branch_pc);
                    changed = true;
                }
            }
            removals.sort_unstable();
            if !changed {
                break;
            }
        }
        // Remove gotos that became unreachable after branch retargeting:
        // a goto immediately following another goto or an unconditional
        // terminator with no remaining reference to its position is dead code.
        loop {
            let mut targets: Vec<u32> = Vec::new();
            for (index, fixup) in self.fixups.iter().enumerate() {
                if self.code.get(fixup.branch_pc as usize).copied() == Some(0xa7)
                    && fixup.branch_pc == fixup_targets[index]
                {
                    continue;
                }
                targets.push(fixup_targets[index]);
            }
            for fixup in &self.switch_fixups {
                if let Some(offset) = self.labels[fixup.label].offset {
                    targets.push(offset);
                }
            }
            for handler in &self.pending_handlers {
                if let Some(offset) = self.labels[handler.handler].offset {
                    targets.push(offset);
                }
            }
            let mut dead: Vec<u32> = Vec::new();
            for (index, fixup) in self.fixups.iter().enumerate() {
                if self.code.get(fixup.branch_pc as usize).copied() != Some(0xa7)
                    || removals.contains(&fixup.branch_pc)
                {
                    continue;
                }
                let pc = fixup.branch_pc;
                if targets.contains(&pc) {
                    continue;
                }
                let prev_is_goto = self.fixups.iter().enumerate().any(|(other_index, other)| {
                    other_index != index
                        && self.code.get(other.branch_pc as usize).copied() == Some(0xa7)
                        && other.branch_pc + 3 == pc
                        && !removals.contains(&other.branch_pc)
                });
                let prev_is_terminator = pc > 0 && self.terminators.contains(&(pc - 1));
                if prev_is_goto || prev_is_terminator {
                    dead.push(pc);
                }
            }
            if dead.is_empty() {
                break;
            }
            dead.sort_unstable();
            dead.dedup();
            // Extend fixup_targets remapping for newly removed dead gotos by
            // applying immediately alongside existing removals.
            removals.extend(dead);
            removals.sort_unstable();
            removals.dedup();
        }
        (fixup_targets, removals)
    }
}
