use super::*;

pub(crate) fn name_is_type_in_scope(name: &str, ctx: &ExtractContext<'_>) -> bool {
    if ctx.local_types.contains_key(name) {
        return true;
    }
    if ctx.resolver.declared.contains_key(name) || ctx.resolver.imports.contains_key(name) {
        return true;
    }
    if !name.contains('.')
        && ctx.resolver.wildcard_imports.iter().any(|prefix| {
            let candidate = alloc::format!("{}/{}", prefix.replace('.', "/"), name);
            crate::jdk_lookup::class_exists(&candidate)
                || ctx
                    .resolver
                    .declared
                    .values()
                    .any(|value| value == &candidate)
                || ctx.resolver.type_meta.contains_key(&candidate)
        })
    {
        return true;
    }
    if let Some(last) = ctx.current_class.rsplit('/').next() {
        if let Some(simple) = last.rsplit('$').next() {
            if simple == name {
                return true;
            }
        }
    }
    false
}
pub(crate) fn resolve_context_type_name(name: &str, ctx: &ExtractContext<'_>) -> String {
    if !name.contains('.') && !ctx.current_class.is_empty() {
        let package_prefix = if ctx.resolver.package.is_empty() {
            String::new()
        } else {
            alloc::format!("{}/", ctx.resolver.package.replace('.', "/"))
        };
        if let Some(rest) = ctx.current_class.strip_prefix(&package_prefix) {
            let mut parts: Vec<&str> = rest.split('$').collect();
            if let Some(last) = parts.last_mut() {
                // Strip local-class numeric prefix (e.g. 1Local) for scope key lookup.
                if let Some(pos) = last.find(|ch: char| !ch.is_ascii_digit())
                    && pos > 0
                {
                    // Keep as-is; declared keys for local classes are not nested-scope keys.
                }
            }
            while !parts.is_empty() {
                let candidate = alloc::format!("{}.{}", parts.join("."), name);
                if let Some(internal) = ctx.resolver.declared.get(&candidate) {
                    return internal.clone();
                }
                parts.pop();
            }
        }
    }
    ctx.resolver.resolve_name(name)
}
pub(crate) fn resolve_context_nested_type(name: &str, ctx: &ExtractContext<'_>) -> Option<String> {
    let mut queue: Vec<String> = Vec::new();
    let mut current = ctx.current_class.clone();
    while !current.is_empty() {
        let candidate = format!("{current}${name}");
        if ctx.resolver.type_meta.contains_key(&candidate)
            || crate::jdk_lookup::class_exists(&candidate)
        {
            return Some(candidate);
        }
        queue.push(current.clone());
        if let Some(index) = current.rfind('$') {
            current.truncate(index);
        } else {
            current.clear();
        }
    }
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut index = 0usize;
    while index < queue.len() {
        let cls = queue[index].clone();
        index += 1;
        if !visited.insert(cls.clone()) {
            continue;
        }
        let supers: Vec<String> = if let Some((super_name, interfaces)) = ctx.type_supers.get(&cls)
        {
            core::iter::once(super_name.clone())
                .chain(interfaces.iter().cloned())
                .collect()
        } else if let Some(info) = crate::jdk_lookup::class_info(&cls) {
            core::iter::once(info.super_name.to_string())
                .chain(info.interfaces.iter().map(|value| (*value).to_string()))
                .collect()
        } else {
            Vec::new()
        };
        for parent in supers {
            if parent == "java/lang/Object" || parent.is_empty() {
                continue;
            }
            let candidate = format!("{parent}${name}");
            if ctx.resolver.type_meta.contains_key(&candidate)
                || crate::jdk_lookup::class_exists(&candidate)
            {
                return Some(candidate);
            }
            if !visited.contains(&parent) {
                queue.push(parent);
            }
        }
    }
    None
}
pub(crate) fn resolve_type_internal(name: &str, ctx: &ExtractContext<'_>) -> String {
    if let Some(local) = ctx.local_types.get(name) {
        local.clone()
    } else if !name.contains('.') {
        resolve_context_nested_type(name, ctx)
            .unwrap_or_else(|| resolve_context_type_name(name, ctx))
    } else {
        resolve_context_type_name(name, ctx)
    }
}
pub(crate) fn extract_permitted_subclasses(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<String> {
    let Some(clause) = node.child_node(SyntaxKind::PermitsClause) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    if let Some(list) = clause.child_node(SyntaxKind::TypeList) {
        for ty in list.children_nodes(SyntaxKind::TypeRef) {
            if let JType::Object(name) = type_from_ref(&ty, ctx) {
                result.push(name);
            }
        }
    }
    result
}
pub(crate) fn type_from_ref(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> JType {
    let concrete = if node.kind() == SyntaxKind::TypeRef {
        node.children()
            .iter()
            .filter_map(sprocket_cst::SyntaxElement::as_node)
            .find(|child| child.kind() != SyntaxKind::Annotation)
            .unwrap_or(node)
    } else {
        node
    };
    match concrete.kind() {
        SyntaxKind::PrimitiveType => {
            let text = concrete
                .first_token()
                .map(|token| token.text().to_string())
                .unwrap_or_default();
            match text.as_str() {
                "byte" => JType::Byte,
                "short" => JType::Short,
                "char" => JType::Char,
                "int" => JType::Int,
                "long" => JType::Long,
                "float" => JType::Float,
                "double" => JType::Double,
                "boolean" => JType::Boolean,
                _ => JType::Int,
            }
        }
        SyntaxKind::VoidType => JType::Void,
        SyntaxKind::NamedType => {
            let name = concrete
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if name == "var"
                && !ctx.local_types.contains_key("var")
                && !ctx.type_var_erasures.contains_key("var")
            {
                return JType::Object("var".into());
            }
            if let Some(erased) = ctx.type_var_erasures.get(&name) {
                return erased.clone();
            }
            if let Some((qualifier, rest)) = name.split_once('.')
                && let Some(JType::Object(base)) = ctx.type_var_erasures.get(qualifier)
            {
                let suffix = rest.replace('.', "$");
                return JType::Object(format!("{base}${suffix}"));
            }
            JType::Object(resolve_type_internal(&name, ctx))
        }
        SyntaxKind::ArrayType => {
            let element = concrete
                .child_node(SyntaxKind::TypeRef)
                .map_or(JType::Object("java/lang/Object".into()), |ty| {
                    type_from_ref(&ty, ctx)
                });
            JType::Array(Box::new(element))
        }
        _ => {
            ctx.error(concrete, "unsupported type syntax");
            JType::Object("java/lang/Object".into())
        }
    }
}
