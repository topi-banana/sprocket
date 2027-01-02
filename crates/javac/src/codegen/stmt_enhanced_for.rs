use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_enhanced_for_stmt(
        &mut self,
        var_name: &str,
        var_ty: &JType,
        gtype_sig: &Option<String>,
        iterable: &Expr,
        body: &Stmt,
        line: &u32,
    ) {
        let iter_ty = self.expr_type(iterable);
        self.push_scope();
        if let JType::Array(element) = iter_ty.clone() {
            let array_element = element.as_ref().clone();
            let element_ty = if is_var_type(var_ty) {
                array_element.clone()
            } else {
                var_ty.clone()
            };
            self.set_line(*line);
            self.emit_expr(iterable);
            let array_slot = self.allocate_slot(1);
            self.emit_store(&iter_ty, array_slot);
            let start = self.code.len() as u32;
            self.declare_local("", iter_ty.clone(), array_slot, start);
            let length_slot = self.allocate_slot(1);
            self.emit_load(&iter_ty, array_slot);
            self.pop_stack();
            self.emit_op(0xbe);
            self.push_stack(VType::Int);
            self.emit_store(&JType::Int, length_slot);
            let start = self.code.len() as u32;
            self.declare_local("", JType::Int, length_slot, start);
            let index_slot = self.allocate_slot(1);
            self.emit_int(0);
            self.emit_store(&JType::Int, index_slot);
            let start = self.code.len() as u32;
            self.declare_local("", JType::Int, index_slot, start);
            let head = self.new_label();
            let cont = self.new_label();
            let end = self.new_label();
            self.place_label(head);
            self.mark_frame_needed(head);
            self.emit_load(&JType::Int, index_slot);
            self.emit_load(&JType::Int, length_slot);
            self.pop_stack();
            self.pop_stack();
            self.emit_branch(0xa2, end);
            let var_slot = self.allocate_slot(element_ty.slots());
            self.emit_load(&iter_ty, array_slot);
            self.emit_load(&JType::Int, index_slot);
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_load_opcode(&array_element));
            self.push_stack(VType::from_jtype(&array_element));
            self.convert_stack_line(&array_element, &element_ty, Some(*line));
            self.emit_store(&element_ty, var_slot);
            self.push_scope();
            let start = self.code.len() as u32;
            self.declare_local(var_name, element_ty.clone(), var_slot, start);
            let loop_gtype = if is_var_type(var_ty) {
                match self.expr_gtype(iterable) {
                    GType::Array(element) => *element,
                    _ => GType::from_jtype(&array_element),
                }
            } else {
                gtype_sig
                    .as_deref()
                    .map(parse_type_signature)
                    .unwrap_or_else(|| GType::from_jtype(var_ty))
            };
            if let Some(local) = self.locals.last_mut() {
                local.gty = loop_gtype;
            }
            self.loops.push(LoopContext {
                break_label: end,
                continue_label: Some(cont),
                finalizer_depth: self.finalizers.len(),
                scope_depth: self.scopes.len(),
                is_switch: false,
            });
            self.emit_stmt(body);
            self.loops.pop();
            self.pop_scope();
            if self.reachable {
                self.place_label(cont);
                self.set_line(*line);
                self.emit_u1(0x84, index_slot as u8);
                self.code.push(1);
                self.emit_goto_no_chain(head);
            }
            self.pop_scope();
            self.place_label(end);
        } else {
            let iterable_gtype = match iterable {
                Expr::Cast {
                    ty, extra_bounds, ..
                } if !extra_bounds.is_empty() => {
                    let mut bounds = alloc::vec![GType::from_jtype(ty)];
                    bounds.extend(extra_bounds.iter().map(GType::from_jtype));
                    GType::Intersection(bounds)
                }
                _ => self.expr_gtype(iterable),
            };
            let iterable_element_gtype = self
                .gtype_as_super_args(&iterable_gtype, "java/lang/Iterable")
                .and_then(|args| args.into_iter().next())
                .unwrap_or_else(|| GType::object("java/lang/Object"));
            let source_element_ty = iterable_element_gtype.erase(&self.type_bounds);
            let source_element_ty = if source_element_ty.is_reference() {
                source_element_ty
            } else {
                JType::Object("java/lang/Object".into())
            };
            let element_ty = if is_var_type(var_ty) {
                source_element_ty.clone()
            } else {
                var_ty.clone()
            };
            let erased_name = match &iter_ty {
                JType::Object(name) => name.clone(),
                _ => "java/lang/Iterable".into(),
            };
            let erased_is_iterable = self.program.is_assignable(
                &JType::Object(erased_name.clone()),
                &JType::Object("java/lang/Iterable".into()),
            );
            let (owner, need_iterable_cast) = if erased_is_iterable {
                (erased_name, false)
            } else {
                ("java/lang/Iterable".to_string(), true)
            };
            self.set_line(*line);
            self.emit_expr_typed(iterable);
            if need_iterable_cast {
                let class_index = self.pool.class("java/lang/Iterable");
                self.emit_u2(0xc0, class_index);
                if let Some(top) = self.stack.last_mut() {
                    *top = VType::Object("java/lang/Iterable".into());
                }
            }
            self.pop_stack();
            let iterator_info = self
                .program
                .resolve_method_for(&owner, "iterator", &[], Some(&self.class.internal_name))
                .or_else(|| external_method_info(self.program, &owner, "iterator", &[], false));
            let iterator_descriptor = iterator_info.as_ref().map_or_else(
                || "()Ljava/util/Iterator;".to_string(),
                |info| info.descriptor.clone(),
            );
            let iterator_ty = JType::Object("java/util/Iterator".into());
            let iterator_slot = self.allocate_slot(1);
            if external_is_interface(&owner)
                || self
                    .program
                    .class_by_internal(&owner)
                    .is_some_and(|class| class.flags & sprocket_semantic::model::ACC_INTERFACE != 0)
                || sprocket_jdk::is_interface(&owner)
            {
                let method =
                    self.pool
                        .interface_methodref(&owner, "iterator", &iterator_descriptor);
                self.emit_u2(0xb9, method);
                self.code.push(1);
                self.code.push(0);
            } else {
                let method = self
                    .pool
                    .methodref(&owner, "iterator", &iterator_descriptor);
                self.emit_u2(0xb6, method);
            }
            self.push_stack(VType::Object("java/util/Iterator".into()));
            self.emit_store(&iterator_ty, iterator_slot);
            let start = self.code.len() as u32;
            self.declare_local("", iterator_ty.clone(), iterator_slot, start);
            let head = self.new_label();
            let end = self.new_label();
            self.place_label(head);
            self.mark_frame_needed(head);
            self.emit_load(&iterator_ty, iterator_slot);
            self.pop_stack();
            let has_next = self
                .pool
                .interface_methodref("java/util/Iterator", "hasNext", "()Z");
            self.emit_u2(0xb9, has_next);
            self.code.push(1);
            self.code.push(0);
            self.push_stack(VType::Int);
            self.pop_stack();
            self.emit_branch(0x99, end);
            let var_slot = self.allocate_slot(element_ty.slots());
            self.emit_load(&iterator_ty, iterator_slot);
            self.pop_stack();
            let next =
                self.pool
                    .interface_methodref("java/util/Iterator", "next", "()Ljava/lang/Object;");
            self.emit_u2(0xb9, next);
            self.code.push(1);
            self.code.push(0);
            self.push_stack(VType::Object("java/lang/Object".into()));
            let actual_next_ty = JType::Object("java/lang/Object".into());
            if !is_var_type(var_ty) && !var_ty.is_reference() && source_element_ty.is_reference() {
                if source_element_ty != actual_next_ty {
                    self.convert_stack_line(&actual_next_ty, &source_element_ty, Some(*line));
                }
                self.convert_stack_line(&source_element_ty, &element_ty, Some(*line));
            } else if element_ty != actual_next_ty {
                self.convert_stack_line(&actual_next_ty, &element_ty, Some(*line));
            }
            self.emit_store(&element_ty, var_slot);
            self.push_scope();
            let start = self.code.len() as u32;
            self.declare_local(var_name, element_ty.clone(), var_slot, start);
            if let Some(local) = self.locals.last_mut() {
                local.gty = if is_var_type(var_ty) {
                    iterable_element_gtype.clone()
                } else {
                    gtype_sig
                        .as_deref()
                        .map(parse_type_signature)
                        .unwrap_or_else(|| GType::from_jtype(var_ty))
                };
            }
            self.loops.push(LoopContext {
                break_label: end,
                continue_label: Some(head),
                finalizer_depth: self.finalizers.len(),
                scope_depth: self.scopes.len(),
                is_switch: false,
            });
            self.emit_stmt(body);
            self.loops.pop();
            self.pop_scope();
            if self.reachable {
                if let Stmt::Block(block) = body {
                    self.set_line(block.closing_line);
                }
                self.emit_goto_no_chain(head);
            }
            self.pop_scope();
            self.place_label(end);
        }
    }
}
