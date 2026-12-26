use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn type_closure(&self, ty: &JType) -> Vec<JType> {
        let mut out = Vec::new();
        let mut visited: Vec<String> = Vec::new();
        self.collect_type_closure(ty, &mut out, &mut visited);
        out
    }
    pub(crate) fn collect_type_closure(
        &self,
        ty: &JType,
        out: &mut Vec<JType>,
        visited: &mut Vec<String>,
    ) {
        let key = ty.descriptor();
        if visited.iter().any(|entry| entry == &key) {
            return;
        }
        visited.push(key);
        match ty {
            JType::Object(name) => {
                if name == "java/lang/Object" {
                    out.push(ty.clone());
                    return;
                }
                let is_interface = self
                    .program
                    .class_by_internal(name)
                    .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
                    || crate::jdk_lookup::is_interface(name);
                out.push(ty.clone());
                let (super_name, interfaces) =
                    if let Some(class) = self.program.class_by_internal(name) {
                        (class.super_name.clone(), class.interfaces.clone())
                    } else if let Some(info) = crate::jdk_lookup::class_info(name) {
                        (
                            info.super_name.to_string(),
                            info.interfaces.iter().map(|s| (*s).to_string()).collect(),
                        )
                    } else {
                        ("java/lang/Object".into(), Vec::new())
                    };
                // For interfaces, defer Object until after superinterfaces to
                // mirror javac's closure ordering of specific interfaces first.
                if !is_interface && !super_name.is_empty() && super_name != name.as_str() {
                    self.collect_type_closure(&JType::Object(super_name), out, visited);
                }
                for interface in interfaces {
                    if interface != name.as_str() {
                        self.collect_type_closure(&JType::Object(interface), out, visited);
                    }
                }
                if is_interface {
                    self.collect_type_closure(
                        &JType::Object("java/lang/Object".into()),
                        out,
                        visited,
                    );
                }
            }
            JType::Array(_) => {
                out.push(ty.clone());
                out.push(JType::Object("java/io/Serializable".into()));
                out.push(JType::Object("java/lang/Cloneable".into()));
                out.push(JType::Object("java/lang/Object".into()));
            }
            _ => out.push(ty.clone()),
        }
    }
    pub(crate) fn common_supertype_candidates(&self, types: &[JType]) -> Vec<JType> {
        let Some(first) = types.first() else {
            return alloc::vec![JType::Object("java/lang/Object".into())];
        };
        if types.len() == 1 {
            return alloc::vec![first.clone()];
        }
        if types.iter().all(|ty| ty == first) {
            return alloc::vec![first.clone()];
        }
        for candidate in types {
            if types
                .iter()
                .all(|ty| ty == candidate || self.program.is_assignable(ty, candidate))
            {
                return alloc::vec![candidate.clone()];
            }
        }
        if types.iter().all(|ty| matches!(ty, JType::Array(_))) {
            let elements: Vec<JType> = types
                .iter()
                .map(|ty| match ty {
                    JType::Array(element) => element.as_ref().clone(),
                    other => other.clone(),
                })
                .collect();
            if elements.iter().all(|ty| ty == &elements[0]) {
                return alloc::vec![first.clone()];
            }
            if elements.iter().any(|ty| !ty.is_reference()) {
                return alloc::vec![JType::Object("java/io/Serializable".into())];
            }
            let element = self
                .common_supertype_candidates(&elements)
                .into_iter()
                .next()
                .unwrap_or_else(|| JType::Object("java/lang/Object".into()));
            return alloc::vec![JType::Array(Box::new(element))];
        }
        let first_closure = self.type_closure(first);
        let other_closures: Vec<Vec<JType>> =
            types[1..].iter().map(|ty| self.type_closure(ty)).collect();
        let common: Vec<JType> = first_closure
            .into_iter()
            .filter(|candidate| {
                other_closures
                    .iter()
                    .all(|closure| closure.iter().any(|ty| ty == candidate))
            })
            .collect();
        if common.is_empty() {
            return alloc::vec![JType::Object("java/lang/Object".into())];
        }
        let minimal: Vec<JType> = common
            .iter()
            .filter(|candidate| {
                !common.iter().any(|other| {
                    other != *candidate && self.program.is_assignable(other, candidate)
                })
            })
            .cloned()
            .collect();
        let minimal = if minimal.is_empty() { common } else { minimal };
        let is_interface = |ty: &JType| match ty {
            JType::Object(name) => {
                self.program
                    .class_by_internal(name)
                    .is_some_and(|class| class.flags & crate::model::ACC_INTERFACE != 0)
                    || crate::jdk_lookup::is_interface(name)
            }
            _ => false,
        };
        let mut ordered: Vec<JType> = minimal
            .iter()
            .filter(|ty| !is_interface(ty))
            .cloned()
            .collect();
        ordered.extend(minimal.into_iter().filter(|ty| is_interface(ty)));
        if ordered.is_empty() {
            alloc::vec![JType::Object("java/lang/Object".into())]
        } else {
            ordered
        }
    }
    pub(crate) fn common_supertype_of(&self, types: &[JType]) -> JType {
        self.common_supertype_candidates(types)
            .into_iter()
            .next()
            .unwrap_or_else(|| JType::Object("java/lang/Object".into()))
    }
    pub(crate) fn push_split_handlers_multi(
        &mut self,
        start_pc: u32,
        end_pc: u32,
        gaps: &[u32],
        handler: usize,
        catch_indices: &[u16],
    ) {
        let push_segment = |start: u32, end: u32, pending: &mut Vec<PendingHandler>| {
            for &catch_index in catch_indices {
                pending.push(PendingHandler {
                    start,
                    end,
                    handler,
                    catch_index,
                });
            }
        };
        let mut start = start_pc;
        let mut index = 0usize;
        while index + 1 < gaps.len() {
            let gap_start = gaps[index];
            let gap_end = gaps[index + 1];
            if gap_start > start && gap_start <= end_pc {
                let mut pending = core::mem::take(&mut self.pending_handlers);
                push_segment(start, gap_start.min(end_pc), &mut pending);
                self.pending_handlers = pending;
            }
            start = gap_end;
            index += 2;
        }
        if start < end_pc {
            let mut pending = core::mem::take(&mut self.pending_handlers);
            push_segment(start, end_pc, &mut pending);
            self.pending_handlers = pending;
        }
    }
    #[allow(dead_code)]
    pub(crate) fn push_split_handlers(
        &mut self,
        start_pc: u32,
        end_pc: u32,
        gaps: &[u32],
        handler: usize,
        catch_index: u16,
    ) {
        let mut start = start_pc;
        let mut index = 0usize;
        while index + 1 < gaps.len() {
            let gap_start = gaps[index];
            let gap_end = gaps[index + 1];
            if gap_start > start && gap_start <= end_pc {
                self.pending_handlers.push(PendingHandler {
                    start,
                    end: gap_start.min(end_pc),
                    handler,
                    catch_index,
                });
            }
            start = gap_end;
            index += 2;
        }
        if start < end_pc {
            self.pending_handlers.push(PendingHandler {
                start,
                end: end_pc,
                handler,
                catch_index,
            });
        }
    }
}
