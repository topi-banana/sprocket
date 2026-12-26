use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn finish(mut self) -> CompiledMethod {
        let code_len = self.code.len() as u32;
        if self.locals.iter().any(|local| local.end.is_none()) {
            self.end_all_locals();
        }
        let (fixup_targets, removals) = self.finish_resolve_gotos(code_len);
        self.finish_apply_removals(code_len, &fixup_targets, &removals);
        let code_len = self.code.len() as u32;
        // Build stack map frames for actual branch/switch/handler targets and
        // explicit loop entry points.
        let mut target_offsets: alloc::collections::BTreeSet<u32> =
            alloc::collections::BTreeSet::new();
        for fixup in &self.fixups {
            let off = i16::from_be_bytes([self.code[fixup.position], self.code[fixup.position + 1]])
                as i32;
            target_offsets.insert((fixup.branch_pc as i32 + off) as u32);
        }
        for fixup in &self.switch_fixups {
            let off = i32::from_be_bytes([
                self.code[fixup.position],
                self.code[fixup.position + 1],
                self.code[fixup.position + 2],
                self.code[fixup.position + 3],
            ]);
            target_offsets.insert((fixup.switch_pc as i32 + off) as u32);
        }
        for handler in &self.pending_handlers {
            if let Some(offset) = self.labels[handler.handler].offset {
                target_offsets.insert(offset);
            }
        }
        let mut frame_labels: Vec<(u32, Vec<VType>, Vec<VType>)> = Vec::new();
        for label in &self.labels {
            if !label.frame_needed && !label.referenced {
                continue;
            }
            let Some(offset) = label.offset else {
                continue;
            };
            if !label.frame_needed && !target_offsets.contains(&offset) {
                continue;
            }
            let stack = label.frame_stack.clone().unwrap_or_default();
            let locals = match &label.frame_defined {
                Some(defined) => self.frame_locals_with_defined(defined, offset),
                None => self.frame_locals_at(offset),
            };
            frame_labels.push((offset, locals, stack));
        }
        frame_labels.sort_by_key(|(offset, _, _)| *offset);
        frame_labels.dedup_by_key(|(offset, _, _)| *offset);
        let frames = frame_labels
            .into_iter()
            .map(|(offset, locals, stack)| StackMapFrame {
                offset: offset as u16,
                locals,
                stack,
            })
            .collect();
        let mut local_vars: Vec<CompiledLocalVar> = self
            .locals
            .iter()
            .filter(|local| !local.is_constant)
            .map(|local| {
                let end = local.end.unwrap_or(code_len);
                CompiledLocalVar {
                    name: local.name.clone(),
                    descriptor: local.ty.descriptor(),
                    start: local.start as u16,
                    length: end.saturating_sub(local.start) as u16,
                    slot: local.slot,
                }
            })
            .collect();
        local_vars.sort_by(|left, right| {
            (left.start + left.length)
                .cmp(&(right.start + right.length))
                .then_with(|| left.slot.cmp(&right.slot))
                .then_with(|| left.start.cmp(&right.start))
        });
        let line_table = self
            .lines
            .into_iter()
            .map(|(pc, line)| (pc as u16, line.min(u32::from(u16::MAX)) as u16))
            .collect();
        let mut initial_locals = Vec::new();
        if self.method.flags & ACC_STATIC == 0 {
            if self.method.is_constructor {
                initial_locals.push(VType::UninitializedThis);
            } else {
                initial_locals.push(VType::Object(self.class.internal_name.clone()));
            }
        }
        for param in &self.method.params {
            initial_locals.push(VType::from_jtype(&param.ty));
        }
        let mut exception_table: Vec<(u16, u16, u16, u16)> = self
            .pending_handlers
            .iter()
            .map(|handler| {
                let start = handler.start as u16;
                let end = handler.end as u16;
                let target = self.labels[handler.handler].offset.unwrap_or(0) as u16;
                (start, end, target, handler.catch_index)
            })
            .collect();
        // Mirror javac Code.compressCatchTable.
        let handler_pcs: Vec<u16> = exception_table.iter().map(|entry| entry.2).collect();
        exception_table.retain(|entry| {
            let (start, end, _, _) = *entry;
            !(start == end || (start == end.wrapping_sub(1) && handler_pcs.contains(&start)))
        });
        CompiledMethod {
            name: self.method.name.clone(),
            descriptor: self.method.descriptor.clone(),
            flags: self.method.flags,
            max_stack: self.max_stack,
            max_locals: self.max_locals,
            code: self.code,
            line_table,
            local_vars,
            frames,
            param_names: self
                .method
                .params
                .iter()
                .map(|param| param.name.clone())
                .collect(),
            initial_locals,
            signature: self.method.signature.clone(),
            throws: self.method.throws.clone(),
            annotations: self.method.annotations.clone(),
            invisible_annotations: self.method.invisible_annotations.clone(),
            deprecated: self.method.deprecated,
            annotation_default: self.method.annotation_default.clone(),
            param_synthetic: self
                .method
                .params
                .iter()
                .map(|param| param.synthetic)
                .collect(),
            param_synthetic_flags: self
                .method
                .params
                .iter()
                .map(|param| param.synthetic_flags)
                .collect(),
            param_flags: self
                .method
                .params
                .iter()
                .map(|param| param.param_flags)
                .collect(),
            param_annotations: self
                .method
                .params
                .iter()
                .map(|param| param.annotations.clone())
                .collect(),
            param_invisible_annotations: self
                .method
                .params
                .iter()
                .map(|param| param.invisible_annotations.clone())
                .collect(),
            exception_table,
        }
    }
}
