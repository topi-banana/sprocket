use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn reference_label(&mut self, label: usize, stack: Vec<VType>) {
        let merge = self
            .labels
            .get(label)
            .and_then(|info| info.expected_stack.clone())
            .map(|existing| self.merge_vtype_stacks(&existing, &stack))
            .unwrap_or(stack);
        let current_defined = self.defined.clone();
        let info = &mut self.labels[label];
        info.referenced = true;
        if info.offset.is_some() {
            if info.frame_stack.is_none() {
                info.frame_stack = Some(merge);
            }
        } else {
            if info.expected_stack.is_none() || info.expected_stack.as_ref() != Some(&merge) {
                info.expected_stack = Some(merge);
            }
            let merged_defined = match info.expected_defined.clone() {
                Some(existing) => Self::merge_defined(&existing, &current_defined),
                None => current_defined,
            };
            info.expected_defined = Some(merged_defined);
        }
    }

    pub(crate) fn merge_vtype_stacks(&self, left: &[VType], right: &[VType]) -> Vec<VType> {
        if left.len() != right.len() {
            return right.to_vec();
        }
        left.iter()
            .zip(right.iter())
            .map(|(a, b)| self.merge_vtype(a, b))
            .collect()
    }

    pub(crate) fn merge_vtype(&self, left: &VType, right: &VType) -> VType {
        if left == right {
            return left.clone();
        }
        match (left, right) {
            (VType::Null, other) => other.clone(),
            (other, VType::Null) => other.clone(),
            (VType::Object(_), VType::Object(_)) => {
                let left_ty = vtype_to_jtype(left);
                let right_ty = vtype_to_jtype(right);
                if self.program.is_assignable(&left_ty, &right_ty) {
                    return right.clone();
                }
                if self.program.is_assignable(&right_ty, &left_ty) {
                    return left.clone();
                }
                let lub = self.common_supertype_of(&[left_ty, right_ty]);
                VType::from_jtype(&lub)
            }
            (VType::UninitializedThis, VType::Object(name))
                if name == &self.class.internal_name =>
            {
                VType::Object(name.clone())
            }
            (VType::Object(name), VType::UninitializedThis)
                if name == &self.class.internal_name =>
            {
                VType::Object(name.clone())
            }
            _ => left.clone(),
        }
    }

    pub(crate) fn place_label(&mut self, label: usize) {
        let pc = self.code.len() as u32;
        let expected = self.labels[label].expected_stack.clone();
        let expected_defined = self.labels[label].expected_defined.clone();
        let referenced = self.labels[label].referenced;
        let fallthrough_reachable = self.reachable;
        let fallthrough_stack = self.stack.clone();
        let fallthrough_defined = self.defined.clone();
        let stack = match expected {
            Some(expected) if fallthrough_reachable => {
                self.merge_vtype_stacks(&expected, &fallthrough_stack)
            }
            Some(expected) => expected,
            None => fallthrough_stack,
        };
        let defined = match expected_defined {
            Some(expected) if fallthrough_reachable => {
                Self::merge_defined(&expected, &fallthrough_defined)
            }
            Some(expected) => expected,
            None => fallthrough_defined,
        };
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.frame_stack = Some(stack.clone());
        info.frame_defined = Some(defined.clone());
        self.stack = stack;
        self.defined = defined;
        self.reachable = fallthrough_reachable || referenced;
        self.sync_stack_height();
    }

    #[allow(dead_code)]
    pub(crate) fn place_handler_label(&mut self, label: usize, stack: Vec<VType>) {
        let defined = self.defined.clone();
        self.place_handler_label_defined(label, stack, defined);
    }

    pub(crate) fn place_handler_label_defined(
        &mut self,
        label: usize,
        stack: Vec<VType>,
        defined: Vec<bool>,
    ) {
        let pc = self.code.len() as u32;
        let info = &mut self.labels[label];
        info.offset = Some(pc);
        info.referenced = true;
        info.frame_needed = true;
        info.frame_stack = Some(stack.clone());
        info.expected_stack = Some(stack.clone());
        info.frame_defined = Some(defined.clone());
        info.expected_defined = Some(defined.clone());
        self.stack = stack;
        self.defined = defined;
        self.reachable = true;
        self.sync_stack_height();
    }
}
