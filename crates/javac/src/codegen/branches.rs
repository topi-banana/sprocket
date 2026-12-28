use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_branch(&mut self, opcode: u8, label: usize) {
        let chain_fixed = core::mem::take(&mut self.chain_fixed);
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(opcode);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: false,
            no_chain: opcode == 0xa7 && chain_fixed,
            explicit_no_chain: false,
        });
    }

    pub(crate) fn emit_goto(&mut self, label: usize) {
        self.emit_branch(0xa7, label);
        self.reachable = false;
    }

    pub(crate) fn emit_goto_chain_follow(&mut self, label: usize) {
        self.chain_fixed = false;
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(0xa7);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: false,
            no_chain: false,
            explicit_no_chain: false,
        });
        self.reachable = false;
    }

    pub(crate) fn emit_goto_no_chain(&mut self, label: usize) {
        self.chain_fixed = false;
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(0xa7);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: false,
            no_chain: true,
            explicit_no_chain: true,
        });
        self.reachable = false;
    }

    pub(crate) fn emit_break_goto(&mut self, label: usize) {
        self.chain_fixed = false;
        let stack_after = self.stack.clone();
        self.reference_label(label, stack_after);
        self.flush_line();
        let branch_pc = self.code.len() as u32;
        self.code.push(0xa7);
        let position = self.code.len();
        self.code.extend_from_slice(&[0, 0]);
        self.fixups.push(Fixup {
            position,
            branch_pc,
            label,
            break_goto: true,
            no_chain: false,
            explicit_no_chain: false,
        });
        self.reachable = false;
    }
}
