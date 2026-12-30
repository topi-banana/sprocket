use super::*;

pub(crate) fn extract_class(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    outer: Option<&NestedOuter>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> Option<ClassDecl> {
    // `package` mirrors the compilation unit package; resolver fields are
    // copied onto the resulting class for codegen-time name resolution.
    let declared_flags = parse_modifiers(node);
    let mut flags = declared_flags;
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    let is_local = outer.is_some_and(|parent| parent.local);
    let current_depth = outer.map_or(0, |parent| parent.depth + 1);
    let internal_name = outer.map_or_else(
        || format!("{prefix}{name}"),
        |parent| {
            if parent.local {
                format!("{}${}{}", parent.internal, parent.local_index, name)
            } else {
                format!("{}${name}", parent.internal)
            }
        },
    );
    let static_nested = outer.is_some()
        && !is_local
        && (declared_flags & ACC_STATIC != 0
            || outer.is_some_and(|parent| parent.parent_is_interface));
    let no_outer_this = outer.is_some_and(|parent| parent.no_outer_this);
    let (needs_outer_instance, outer_target, this_level) = if let Some(parent) = outer {
        if no_outer_this {
            let parent_has_outer = ctx.class_stack.last().is_some_and(|entry| entry.3);
            if parent_has_outer {
                let mut idx = ctx.class_stack.len().saturating_sub(1);
                while idx > 0 && ctx.class_stack[idx].2 {
                    idx -= 1;
                }
                if idx > 0 {
                    let target = &ctx.class_stack[idx - 1];
                    (true, Some((target.0.clone(), target.1)), target.1 + 1)
                } else {
                    (false, None, 0)
                }
            } else {
                (false, None, 0)
            }
        } else {
            let needs = if parent.local {
                !parent.enclosing_static
            } else {
                !static_nested && !parent.parent_is_interface
            };
            if needs {
                (
                    true,
                    Some((parent.internal.clone(), parent.this_level)),
                    parent.this_level + 1,
                )
            } else {
                (false, None, 0)
            }
        }
    } else {
        (false, None, 0)
    };
    let _ = needs_outer_instance;
    let (outer_class, outer_field, inner_name, inner_flags) = if let Some(parent) = outer {
        let mut inner_flags = if parent.local {
            declared_flags & (ACC_FINAL | ACC_ABSTRACT)
        } else {
            let mut values = declared_flags;
            if parent.parent_is_interface {
                values |= ACC_PUBLIC | ACC_STATIC;
            } else if static_nested {
                values |= ACC_STATIC;
            }
            values
        };
        if parent.parent_is_interface && !parent.local {
            inner_flags |= ACC_PUBLIC | ACC_STATIC;
        }
        (
            if no_outer_this {
                outer_target.as_ref().map(|(internal, _)| internal.clone())
            } else {
                Some(parent.internal.clone())
            },
            outer_target
                .as_ref()
                .map(|(_, level)| format!("this${}", level)),
            Some(name.clone()),
            inner_flags,
        )
    } else {
        (None, None, None, 0)
    };
    let enclosing_method = if let Some(parent) = outer {
        if parent.local {
            parent
                .enclosing_method
                .as_ref()
                .map(|(method, desc)| (parent.internal.clone(), method.clone(), desc.clone()))
        } else {
            None
        }
    } else {
        None
    };
    if let Some(parent) = outer {
        flags &= !(ACC_STATIC | ACC_PRIVATE | ACC_PROTECTED);
        if declared_flags & ACC_PROTECTED != 0 || parent.parent_is_interface {
            flags |= ACC_PUBLIC;
        }
        if parent.local {
            flags &= !ACC_PUBLIC;
        }
    }
    let nest_host = outer.map(|parent| parent.nest_root.clone());
    let previous_class = ctx.current_class.clone();
    let previous_nest = ctx.current_nest_root.clone();
    let previous_method = ctx.current_method.clone();
    let previous_this_level = ctx.current_this_level;
    let previous_ctor_prologue = ctx.in_ctor_prologue;
    ctx.in_ctor_prologue = false;
    ctx.current_class = internal_name.clone();
    ctx.current_nest_root =
        outer.map_or_else(|| internal_name.clone(), |parent| parent.nest_root.clone());
    ctx.current_method = None;
    ctx.current_this_level = this_level;
    ctx.class_stack.push((
        internal_name.clone(),
        this_level,
        no_outer_this,
        outer_class.is_some(),
    ));
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    if outer.is_some()
        && (static_nested || outer.is_some_and(|parent| parent.local && parent.enclosing_static))
    {
        ctx.type_var_names.clear();
        ctx.type_var_erasures.clear();
    }
    if !ctx.type_var_names.is_empty() {
        ctx.generic_enclosing_classes.insert(internal_name.clone());
    }
    let type_params_sig = enter_type_params(node, ctx);
    let super_node = node
        .child_node(SyntaxKind::ExtendsClause)
        .and_then(|clause| clause.child_node(SyntaxKind::TypeRef));
    let super_name = super_node.as_ref().map_or_else(
        || "java/lang/Object".to_string(),
        |ty| match type_from_ref(ty, ctx) {
            JType::Object(name) => name,
            _ => "java/lang/Object".to_string(),
        },
    );
    let mut interfaces = Vec::new();
    let mut interface_nodes = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ImplementsClause) {
        if let Some(list) = clause.child_node(SyntaxKind::TypeList) {
            for ty in list.children_nodes(SyntaxKind::TypeRef) {
                if let JType::Object(name) = type_from_ref(&ty, ctx) {
                    interfaces.push(name);
                }
                interface_nodes.push(ty);
            }
        }
    }
    ctx.type_supers.insert(
        internal_name.clone(),
        (super_name.clone(), interfaces.clone()),
    );
    let mut class_enclosing_args = ctx.enclosing_type_args.clone();
    if let Some(args) = super_node
        .as_ref()
        .and_then(|node| type_node_own_args_signature(node, ctx))
    {
        class_enclosing_args.insert(super_name.clone(), args);
    }
    for (interface, node) in interfaces.iter().zip(interface_nodes.iter()) {
        if let Some(args) = type_node_own_args_signature(node, ctx) {
            class_enclosing_args.insert(interface.clone(), args);
        }
    }
    let mut class_signature = None;
    let super_generic = super_node
        .as_ref()
        .is_some_and(|ty| type_ref_has_generics(ty, ctx));
    let enclosing_generic_super = outer.is_some_and(|parent| parent.local)
        && ctx.generic_enclosing_classes.contains(&super_name);
    let interfaces_generic = interface_nodes
        .iter()
        .any(|ty| type_ref_has_generics(ty, ctx));
    if type_params_sig.is_some() || super_generic || interfaces_generic || enclosing_generic_super {
        let mut sig = type_params_sig.clone().unwrap_or_default();
        if enclosing_generic_super && !super_generic {
            sig.push_str(&format!("L{super_name};"));
        } else {
            sig.push_str(&super_node.as_ref().map_or_else(
                || "Ljava/lang/Object;".to_string(),
                |ty| type_signature(ty, ctx),
            ));
        }
        for ty in &interface_nodes {
            sig.push_str(&type_signature(ty, ctx));
        }
        class_signature = Some(sig);
    }
    flags |= ACC_SUPER;
    let line = node.child_token(SyntaxKind::KwClass).map_or_else(
        || ctx.lines.line(node.range().start()),
        |token| ctx.lines.line(token.range().start()),
    );
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let body = node.child_node(SyntaxKind::ClassBody)?;
    let previous_depth = ctx.current_depth;
    let previous_enclosing_args = ctx.enclosing_type_args.clone();
    ctx.enclosing_type_args = class_enclosing_args;
    ctx.current_depth = current_depth;
    let (fields, methods, static_init, instance_init, has_explicit_constructor) =
        extract_class_members(
            &body,
            package,
            source_file,
            &internal_name,
            flags,
            current_depth,
            this_level,
            &ctx.current_nest_root.clone(),
            ctx,
            nested_classes,
        );
    let is_sealed = parse_sealed_modifier(node);
    let permitted_subclasses = extract_permitted_subclasses(node, ctx);
    let mut class = finish_class(
        node,
        name,
        internal_name,
        flags,
        super_name,
        interfaces,
        class_signature,
        line,
        annotations,
        invisible_annotations,
        deprecated,
        outer_class,
        outer_field,
        inner_name,
        inner_flags,
        nest_host,
        is_local,
        enclosing_method,
        has_explicit_constructor,
        fields,
        methods,
        static_init,
        instance_init,
        ctx,
        source_file,
        outer.is_some(),
    );
    class.is_sealed = is_sealed;
    class.permitted_subclasses = permitted_subclasses;
    ctx.current_depth = previous_depth;
    ctx.enclosing_type_args = previous_enclosing_args;
    ctx.current_this_level = previous_this_level;
    ctx.class_stack.pop();
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    ctx.current_class = previous_class;
    ctx.current_nest_root = previous_nest;
    ctx.current_method = previous_method;
    ctx.in_ctor_prologue = previous_ctor_prologue;
    Some(class)
}
