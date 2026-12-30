use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub(crate) fn clear_locals_below_scope(&mut self, scope_depth: usize) {
        if self.scopes.len() <= scope_depth {
            return;
        }
        let mut ranges: Vec<(u16, u16)> = Vec::new();
        for scope in self.scopes.iter().skip(scope_depth) {
            for &index in scope {
                if let Some(local) = self.locals.get(index)
                    && !local.is_constant
                {
                    ranges.push((local.slot, local.ty.slots()));
                }
            }
        }
        for (slot, size) in ranges {
            self.clear_defined_range(slot, size);
        }
    }

    pub(crate) fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            let pc = self.code.len() as u32;
            let mut to_clear: Vec<(u16, u16)> = Vec::new();
            for index in scope {
                if let Some(local) = self.locals.get_mut(index) {
                    local.end = Some(pc);
                    if !local.is_constant {
                        to_clear.push((local.slot, local.ty.slots()));
                    }
                }
            }
            if !to_clear.is_empty() {
                self.chain_fixed = true;
            }
            for (slot, size) in to_clear {
                self.clear_defined_range(slot, size);
            }
        }
    }

    pub(crate) fn allocate_slot(&mut self, size: u16) -> u16 {
        let mut slot = self.slot_floor;
        loop {
            let mut conflict = false;
            for local in &self.locals {
                if local.end.is_some() || local.is_constant {
                    continue;
                }
                let local_size = local.ty.slots();
                let local_end = local.slot + local_size;
                let candidate_end = slot + size;
                if slot < local_end && local.slot < candidate_end {
                    conflict = true;
                    slot = local_end;
                    break;
                }
            }
            if !conflict {
                if slot + size > self.max_locals {
                    self.max_locals = slot + size;
                }
                return slot;
            }
        }
    }

    pub(crate) fn allocate_fresh_slot(&mut self, size: u16) -> u16 {
        let slot = self.max_locals;
        if slot + size > self.max_locals {
            self.max_locals = slot + size;
        }
        slot
    }

    pub(crate) fn declare_local(&mut self, name: &str, ty: JType, slot: u16, start: u32) {
        let index = self.locals.len();
        let gty = GType::from_jtype(&ty);
        self.locals.push(LocalVarInfo {
            name: name.to_string(),
            ty,
            gty,
            slot,
            start,
            end: None,
            const_value: None,
            is_constant: false,
        });
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(index);
        }
        if slot + self.locals[index].ty.slots() > self.max_locals {
            self.max_locals = slot + self.locals[index].ty.slots();
        }
    }

    pub(crate) fn active_local(&self, name: &str) -> Option<(u16, JType)> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .map(|(_, local)| (local.slot, local.ty.clone()))
    }

    pub(crate) fn active_local_gtype(&self, name: &str) -> Option<GType> {
        self.locals
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| *index >= self.local_visibility_floor)
            .find(|(_, local)| local.end.is_none() && local.name == name)
            .map(|(_, local)| local.gty.clone())
    }

    pub(crate) fn end_all_locals(&mut self) {
        let pc = self.code.len() as u32;
        for local in &mut self.locals {
            if local.end.is_none() {
                local.end = Some(pc);
            }
        }
        self.scopes.clear();
    }
}
