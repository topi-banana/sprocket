use super::*;

pub(crate) struct FreeVarScanner<'a, 'm> {
    pub(crate) classes: &'a [ClassDecl],
    pub(crate) memo: &'m mut CaptureMemo,
    pub(crate) vars: Vec<FreeVarSym>,
    pub(crate) seen: BTreeSet<String>,
}

impl<'a, 'm> FreeVarScanner<'a, 'm> {
    pub(crate) fn add_free_sym(&mut self, sym: FreeVarSym) {
        if self.seen.insert(sym.origin.clone()) {
            self.vars.push(sym);
        }
    }

    pub(crate) fn add_class_freevars(&mut self, class_name: &str) {
        let Some(index) = self
            .classes
            .iter()
            .position(|class| class.internal_name == class_name)
        else {
            return;
        };
        if !class_inside_local(&self.classes[index], self.classes) {
            return;
        }
        let fvs = compute_class_freevars(index, self.classes, self.memo);
        for sym in fvs.into_iter().rev() {
            self.add_free_sym(sym);
        }
    }

    pub(crate) fn scan_class_body(&mut self, index: usize, base_env: &ScanEnv) {
        let class = &self.classes[index];
        let field_chain = class_field_chain(index, self.classes);
        for item in class.static_init.iter().chain(class.instance_init.iter()) {
            match item {
                InitItem::Field { expr, .. } => {
                    self.scan_expr(expr, base_env, &field_chain);
                }
                InitItem::Block(block) => {
                    self.scan_block(block, base_env, &field_chain, None);
                }
            }
        }
        for method in &class.methods {
            let mut env = base_env.clone();
            let bindings = method_scope_bindings(&class.internal_name, method);
            env.push_scope(bindings);
            let body = method.body.as_ref();
            let is_constructor = method.is_constructor;
            let super_class = class.super_name.clone();
            let has_explicit_call = body
                .is_some_and(|body| block_has_constructor_call(&body.statements, is_constructor));
            let has_this_call =
                body.is_some_and(|body| block_has_this_constructor_call(&body.statements));
            if is_constructor && !has_this_call && (method.synthetic_default || !has_explicit_call)
            {
                self.add_class_freevars(&super_class);
            }
            if let Some(body) = body {
                self.scan_block(
                    body,
                    &env,
                    &field_chain,
                    if is_constructor {
                        Some(super_class.as_str())
                    } else {
                        None
                    },
                );
            }
            // Local classes declared in this method see this method's locals.
            let child_indices: Vec<usize> = self
                .classes
                .iter()
                .enumerate()
                .filter(|(_, child)| {
                    child.outer.as_deref() == Some(class.internal_name.as_str())
                        && child.is_local
                        && child
                            .enclosing_method
                            .as_ref()
                            .is_some_and(|(owner, name, desc)| {
                                owner == &class.internal_name
                                    && method.name == *name
                                    && method_matches_enclosing(method, desc)
                            })
                })
                .map(|(idx, _)| idx)
                .collect();
            for child in child_indices {
                self.scan_class_body(child, &env);
            }
        }
        // Member classes of this class (but not local classes handled above).
        let member_children: Vec<usize> = self
            .classes
            .iter()
            .enumerate()
            .filter(|(_, child)| {
                child.outer.as_deref() == Some(class.internal_name.as_str())
                    && !child.is_local
                    && child.enclosing_method.is_none()
            })
            .map(|(idx, _)| idx)
            .collect();
        for child in member_children {
            self.scan_class_body(child, base_env);
        }
    }
}
