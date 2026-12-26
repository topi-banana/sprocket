use super::*;

#[derive(Clone)]
pub(crate) struct OuterRegion {
    pub(crate) class_idx: usize,
    pub(crate) is_ctor: bool,
    pub(crate) locals: BTreeSet<String>,
}

pub(crate) struct OuterNeedScanner<'a> {
    pub(crate) classes: &'a [ClassDecl],
    pub(crate) needs: Vec<bool>,
}

impl<'a> OuterNeedScanner<'a> {
    pub(crate) fn class_chain(&self, class_idx: usize) -> Vec<String> {
        let mut chain = Vec::new();
        let mut current = self.classes[class_idx].outer.clone();
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            if !self.classes.iter().any(|c| c.internal_name == name) {
                break;
            }
            chain.push(name.clone());
            current = self
                .classes
                .iter()
                .find(|c| c.internal_name == name)
                .and_then(|c| c.outer.clone());
        }
        chain
    }

    pub(crate) fn mark_chain(
        &mut self,
        class_idx: usize,
        target: &str,
        is_ctor: bool,
        match_subtype: bool,
    ) {
        if target == self.classes[class_idx].internal_name {
            return;
        }
        let chain = self.class_chain(class_idx);
        let mut links = None;
        for (index, candidate) in chain.iter().enumerate() {
            let matched = candidate == target
                || (match_subtype
                    && is_subtype(
                        &JType::Object(candidate.clone()),
                        &JType::Object(target.to_string()),
                        self.classes,
                    ));
            if matched {
                links = Some(index + 1);
                break;
            }
        }
        let Some(link_count) = links else {
            return;
        };
        for link in 0..link_count {
            if is_ctor && link == 0 {
                continue;
            }
            let owner = if link == 0 {
                self.classes[class_idx].internal_name.clone()
            } else {
                chain[link - 1].clone()
            };
            if let Some(owner_idx) = self
                .classes
                .iter()
                .position(|candidate| candidate.internal_name == owner)
            {
                if self.classes[owner_idx].outer_field.is_some() {
                    self.needs[owner_idx] = true;
                }
            }
        }
    }

    pub(crate) fn name_needs_outer(&mut self, region: &OuterRegion, name: &str, is_call: bool) {
        if !is_call && region.locals.contains(name) {
            return;
        }
        let class_idx = region.class_idx;
        if is_call {
            if lookup_method_start(class_idx, name, self.classes).is_some() {
                return;
            }
        } else {
            match lookup_field_start(class_idx, name, self.classes) {
                FieldLookup::Found { .. } => return,
                FieldLookup::Blocked | FieldLookup::None => {}
            }
        }
        let chain = self.class_chain(class_idx);
        for outer_name in chain {
            let Some(outer_idx) = self
                .classes
                .iter()
                .position(|candidate| candidate.internal_name == outer_name)
            else {
                continue;
            };
            if is_call {
                if let Some(is_static) = lookup_method_start(outer_idx, name, self.classes) {
                    if !is_static {
                        self.mark_chain(class_idx, &outer_name, region.is_ctor, false);
                    }
                    return;
                }
            } else {
                match lookup_field_start(outer_idx, name, self.classes) {
                    FieldLookup::Found { is_static } => {
                        if !is_static {
                            self.mark_chain(class_idx, &outer_name, region.is_ctor, false);
                        }
                        return;
                    }
                    FieldLookup::Blocked => return,
                    FieldLookup::None => {}
                }
            }
        }
    }
}

pub(crate) fn analyze_outer_field_needs(classes: &[ClassDecl]) -> Vec<bool> {
    let mut needs: Vec<bool> = classes
        .iter()
        .map(|class| {
            is_subtype(
                &JType::Object(class.internal_name.clone()),
                &JType::Object("java/io/Serializable".into()),
                classes,
            )
        })
        .collect();
    {
        let mut scanner = OuterNeedScanner { classes, needs };
        for class_idx in 0..classes.len() {
            let class = &classes[class_idx];
            for item in class.static_init.iter().chain(class.instance_init.iter()) {
                match item {
                    InitItem::Field { expr, .. } => {
                        let region = OuterRegion {
                            class_idx,
                            is_ctor: false,
                            locals: BTreeSet::new(),
                        };
                        scanner.scan_expr(expr, &region);
                    }
                    InitItem::Block(block) => {
                        let mut locals = BTreeSet::new();
                        let mut infos = Vec::new();
                        collect_local_binding_infos_block(block, &mut infos);
                        for (name, _, _) in infos {
                            locals.insert(name);
                        }
                        let region = OuterRegion {
                            class_idx,
                            is_ctor: false,
                            locals,
                        };
                        scanner.scan_block(block, &region);
                    }
                }
            }
            for method in &class.methods {
                let mut locals = BTreeSet::new();
                for param in &method.params {
                    if !param.synthetic && !param.name.is_empty() {
                        locals.insert(param.name.clone());
                    }
                }
                if let Some(body) = &method.body {
                    let mut infos = Vec::new();
                    collect_local_binding_infos_block(body, &mut infos);
                    for (name, _, _) in infos {
                        locals.insert(name);
                    }
                }
                let region = OuterRegion {
                    class_idx,
                    is_ctor: method.is_constructor,
                    locals,
                };
                if method.is_constructor {
                    let has_this_call = method.body.as_ref().is_some_and(|body| {
                        body.statements.iter().any(|statement| {
                            matches!(
                                statement,
                                Stmt::Expr {
                                    expr: Expr::Call { callee, .. },
                                    ..
                                } if matches!(callee.as_ref(), Expr::This(_))
                            )
                        })
                    });
                    let has_qualified_super = method.body.as_ref().is_some_and(|body| {
                        body.statements.iter().any(|statement| {
                            matches!(
                                statement,
                                Stmt::Expr {
                                    expr: Expr::Call { callee, .. },
                                    ..
                                } if matches!(
                                    callee.as_ref(),
                                    Expr::SuperQualifier(..) | Expr::QualifiedSuper(..)
                                )
                            )
                        })
                    });
                    if !has_this_call
                        && !has_qualified_super
                        && let Some(super_idx) = classes
                            .iter()
                            .position(|item| item.internal_name == class.super_name)
                    {
                        let super_class = &classes[super_idx];
                        if super_class.outer_field.is_some()
                            && let Some(target) = super_class.outer.clone()
                        {
                            scanner.mark_chain(class_idx, &target, true, true);
                        }
                    }
                }
                if let Some(body) = &method.body {
                    scanner.scan_block(body, &region);
                }
            }
        }
        needs = scanner.needs;
    }
    needs
}
