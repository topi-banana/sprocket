use super::*;

pub(crate) fn is_interface_type_name(internal: &str) -> bool {
    let simple = internal.rsplit('/').next().unwrap_or(internal);
    matches!(
        simple,
        "Comparable"
            | "Runnable"
            | "Serializable"
            | "Cloneable"
            | "Iterable"
            | "Collection"
            | "List"
            | "Set"
            | "Map"
            | "SortedMap"
            | "NavigableMap"
            | "SortedSet"
            | "NavigableSet"
            | "Queue"
            | "Deque"
            | "Iterator"
            | "ListIterator"
            | "CharSequence"
            | "AutoCloseable"
            | "Closeable"
            | "Appendable"
            | "Readable"
            | "Flushable"
            | "Function"
            | "BiFunction"
            | "Consumer"
            | "BiConsumer"
            | "Supplier"
            | "Predicate"
            | "BiPredicate"
            | "UnaryOperator"
            | "BinaryOperator"
            | "Callable"
            | "Future"
            | "TypeElement"
            | "Element"
            | "Annotation"
            | "AnnotatedElement"
            | "GenericDeclaration"
            | "Type"
            | "TypeVariable"
            | "ParameterizedType"
            | "WildcardType"
            | "GenericArrayType"
            | "JavaFileObject"
            | "FileObject"
            | "Processor"
            | "RoundEnvironment"
            | "DiagnosticListener"
            | "JavaFileManager"
    )
}
pub(crate) fn type_ref_concrete(node: &SyntaxNode) -> SyntaxNode {
    if node.kind() == SyntaxKind::TypeRef {
        node.children()
            .iter()
            .filter_map(sprocket_cst::SyntaxElement::as_node)
            .find(|child| child.kind() != SyntaxKind::Annotation)
            .cloned()
            .unwrap_or_else(|| node.clone())
    } else {
        node.clone()
    }
}
pub(crate) fn type_signature(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    let concrete = type_ref_concrete(node);
    match concrete.kind() {
        SyntaxKind::PrimitiveType => {
            let text = concrete
                .first_token()
                .map(|token| token.text().to_string())
                .unwrap_or_default();
            match text.as_str() {
                "byte" => "B".into(),
                "short" => "S".into(),
                "char" => "C".into(),
                "int" => "I".into(),
                "long" => "J".into(),
                "float" => "F".into(),
                "double" => "D".into(),
                "boolean" => "Z".into(),
                _ => "I".into(),
            }
        }
        SyntaxKind::VoidType => "V".into(),
        SyntaxKind::ArrayType => {
            let element = concrete.child_node(SyntaxKind::TypeRef).map_or_else(
                || "Ljava/lang/Object;".to_string(),
                |ty| type_signature(&ty, ctx),
            );
            format!("[{element}")
        }
        SyntaxKind::NamedType => {
            let name = concrete
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if ctx.type_var_names.iter().any(|var| var == &name) {
                return format!("T{name};");
            }
            let internal = resolve_type_internal(&name, ctx);
            let mut args_signature = String::new();
            if let Some(args) = concrete.child_node(SyntaxKind::TypeArgs)
                && let Some(list) = args.child_node(SyntaxKind::TypeArgList)
            {
                for arg in list.children_nodes(SyntaxKind::TypeArg) {
                    args_signature.push_str(&type_arg_signature(&arg, ctx));
                }
            }
            named_type_signature(
                &internal,
                if args_signature.is_empty() {
                    None
                } else {
                    Some(&args_signature)
                },
                !name.contains('.'),
                ctx,
            )
        }
        _ => "Ljava/lang/Object;".into(),
    }
}
pub(crate) fn named_type_signature(
    internal: &str,
    own_args: Option<&str>,
    implicit_outer_args: bool,
    ctx: &ExtractContext<'_>,
) -> String {
    let (package_prefix, rest) = match internal.rfind('/') {
        Some(index) => (&internal[..=index], &internal[index + 1..]),
        None => ("", internal),
    };
    let segments: Vec<&str> = rest.split('$').collect();
    let mut out = String::from("L");
    out.push_str(package_prefix);
    out.push_str(segments[0]);
    let mut cumulative = format!("{package_prefix}{}", segments[0]);
    let mut last_parent_had_args = false;
    for (index, segment) in segments.iter().enumerate().skip(1) {
        let parent = cumulative.clone();
        cumulative = format!("{cumulative}${segment}");
        let child_static = ctx
            .resolver
            .type_meta
            .get(&cumulative)
            .map(|meta| meta.static_nested)
            .or_else(|| {
                crate::jdk_lookup::class_info(&cumulative)
                    .map(|info| info.inner_flags & ACC_STATIC != 0)
            })
            .unwrap_or(false);
        let parent_params = ctx
            .resolver
            .type_meta
            .get(&parent)
            .map(|meta| meta.type_params.clone())
            .unwrap_or_default();
        let parent_active_names: Vec<&String> = parent_params
            .iter()
            .filter(|name| ctx.type_var_names.iter().any(|var| var == *name))
            .collect();
        if implicit_outer_args && !child_static && !parent_active_names.is_empty() {
            out.push('<');
            for name in parent_active_names {
                out.push('T');
                out.push_str(name);
                out.push(';');
            }
            out.push('>');
            out.push('.');
            out.push_str(segment);
            last_parent_had_args = true;
        } else if implicit_outer_args
            && !child_static
            && ctx.enclosing_type_args.contains_key(&parent)
        {
            out.push('<');
            out.push_str(&ctx.enclosing_type_args[&parent]);
            out.push('>');
            out.push('.');
            out.push_str(segment);
            last_parent_had_args = true;
        } else {
            if index == 1 && !last_parent_had_args {
                // top-level class is already appended; only append $.
            }
            out.push('$');
            out.push_str(segment);
            last_parent_had_args = false;
        }
    }
    if let Some(args) = own_args {
        out.push('<');
        out.push_str(args);
        out.push('>');
    }
    out.push(';');
    out
}
pub(crate) fn type_node_own_args_signature(
    node: &SyntaxNode,
    ctx: &ExtractContext<'_>,
) -> Option<String> {
    let concrete = type_ref_concrete(node);
    let args = concrete.child_node(SyntaxKind::TypeArgs)?;
    let list = args.child_node(SyntaxKind::TypeArgList)?;
    let mut out = String::new();
    for arg in list.children_nodes(SyntaxKind::TypeArg) {
        out.push_str(&type_arg_signature(&arg, ctx));
    }
    if out.is_empty() { None } else { Some(out) }
}
pub(crate) fn type_arg_signature(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    if let Some(wildcard) = node.child_node(SyntaxKind::WildcardType) {
        if wildcard.child_token(SyntaxKind::KwExtends).is_some() {
            return wildcard.child_node(SyntaxKind::TypeRef).map_or_else(
                || "*".to_string(),
                |ty| format!("+{}", type_signature(&ty, ctx)),
            );
        }
        if wildcard.child_token(SyntaxKind::KwSuper).is_some() {
            return wildcard.child_node(SyntaxKind::TypeRef).map_or_else(
                || "*".to_string(),
                |ty| format!("-{}", type_signature(&ty, ctx)),
            );
        }
        return "*".into();
    }
    node.child_node(SyntaxKind::TypeRef)
        .map_or_else(|| "*".into(), |ty| type_signature(&ty, ctx))
}
pub(crate) fn type_params_signature(list: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    let mut out = String::from("<");
    for param in list.children_nodes(SyntaxKind::TypeParam) {
        let Some(name) = param.child_token(SyntaxKind::Ident) else {
            continue;
        };
        out.push_str(name.text());
        let bounds: Vec<SyntaxNode> = param.children_nodes(SyntaxKind::TypeRef);
        if bounds.is_empty() {
            out.push_str(":Ljava/lang/Object;");
            continue;
        }
        let first = &bounds[0];
        let first_internal = {
            let concrete = type_ref_concrete(first);
            if concrete.kind() == SyntaxKind::NamedType {
                let name = concrete
                    .child_node(SyntaxKind::QualifiedName)
                    .map_or_else(String::new, |name| non_trivia_text(&name));
                Some(ctx.resolver.resolve_name(&name))
            } else {
                None
            }
        };
        let first_is_interface = first_internal.as_deref().is_some_and(|internal| {
            ctx.resolver.interface_types.contains(internal) || is_interface_type_name(internal)
        });
        if first_is_interface {
            out.push(':');
            for bound in &bounds {
                out.push(':');
                out.push_str(&type_signature(bound, ctx));
            }
        } else {
            out.push(':');
            out.push_str(&type_signature(first, ctx));
            for bound in &bounds[1..] {
                out.push(':');
                out.push_str(&type_signature(bound, ctx));
            }
        }
    }
    out.push('>');
    out
}
pub(crate) fn type_ref_has_generics(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> bool {
    let concrete = type_ref_concrete(node);
    match concrete.kind() {
        SyntaxKind::ArrayType => concrete
            .child_node(SyntaxKind::TypeRef)
            .is_some_and(|ty| type_ref_has_generics(&ty, ctx)),
        SyntaxKind::NamedType => {
            let name = concrete
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if ctx.type_var_names.iter().any(|var| var == &name) {
                return true;
            }
            concrete.child_node(SyntaxKind::TypeArgs).is_some()
        }
        _ => false,
    }
}
