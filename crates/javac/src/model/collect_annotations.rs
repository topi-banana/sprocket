use super::*;

pub(crate) fn collect_annotation_retentions(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeMap<String, u8> {
    let mut result = BTreeMap::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::AnnotationTypeDecl {
            continue;
        }
        let Some(name) = node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let internal = resolver.resolve_name(name.text());
        let mut retention = 1u8;
        for modifier in node.children_nodes(SyntaxKind::Modifier) {
            let Some(annotation) = modifier.child_node(SyntaxKind::Annotation) else {
                continue;
            };
            let annotation_name = annotation
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            let resolved = resolver.resolve_name(&annotation_name);
            if !resolved.ends_with("/Retention") && annotation_name != "Retention" {
                continue;
            }
            for token in annotation.descendant_tokens() {
                match token.text() {
                    "SOURCE" => retention = 0,
                    "CLASS" => retention = 1,
                    "RUNTIME" => retention = 2,
                    _ => {}
                }
            }
        }
        result.insert(internal, retention);
    }
    result
}
pub(crate) fn collect_array_annotation_elements(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::AnnotationTypeDecl {
            continue;
        }
        let Some(name) = node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let internal = resolver.resolve_name(name.text());
        let descriptor = format!("L{internal};");
        let Some(body) = node.child_node(SyntaxKind::ClassBody) else {
            continue;
        };
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(method) = member.first_child_node() else {
                continue;
            };
            if method.kind() != SyntaxKind::MethodDecl {
                continue;
            }
            let Some(method_name) = method.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let Some(type_ref) = method.child_node(SyntaxKind::TypeRef) else {
                continue;
            };
            let concrete = type_ref_concrete(&type_ref);
            if concrete.kind() == SyntaxKind::ArrayType {
                result.insert(format!("{}|{}", descriptor, method_name.text()));
            }
        }
    }
    for (descriptor, member) in [
        ("Ljava/lang/annotation/Target;", "value"),
        (
            "Ljavax/annotation/processing/SupportedAnnotationTypes;",
            "value",
        ),
        ("Ljavax/annotation/processing/SupportedOptions;", "value"),
        ("Ljava/lang/SuppressWarnings;", "value"),
    ] {
        result.insert(format!("{descriptor}|{member}"));
    }
    result
}
pub(crate) fn collect_interface_types(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::TypeDecl {
            continue;
        }
        let Some(concrete) = node.first_child_node() else {
            continue;
        };
        if !matches!(
            concrete.kind(),
            SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl
        ) {
            continue;
        }
        if let Some(name) = concrete.child_token(SyntaxKind::Ident) {
            result.insert(resolver.resolve_name(name.text()));
        }
    }
    result
}
pub(crate) fn collect_repeatable_containers(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::AnnotationTypeDecl {
            continue;
        }
        let Some(name) = node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let contained = format!("L{};", resolver.resolve_name(name.text()));
        for modifier in node.children_nodes(SyntaxKind::Modifier) {
            let Some(annotation) = modifier.child_node(SyntaxKind::Annotation) else {
                continue;
            };
            let annotation_name = annotation
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if !resolver
                .resolve_name(&annotation_name)
                .ends_with("/Repeatable")
                && annotation_name != "Repeatable"
            {
                continue;
            }
            for descendant in annotation.descendants() {
                if descendant.kind() != SyntaxKind::ClassLiteralExpr {
                    continue;
                }
                let Some(type_ref) = descendant.child_node(SyntaxKind::TypeRef) else {
                    continue;
                };
                let container_name = type_ref_concrete(&type_ref);
                if container_name.kind() == SyntaxKind::NamedType {
                    let name = container_name
                        .child_node(SyntaxKind::QualifiedName)
                        .map_or_else(String::new, |name| non_trivia_text(&name));
                    let container = format!("L{};", resolver.resolve_name(&name));
                    result.insert(contained.clone(), container);
                }
            }
        }
    }
    result
}
pub(crate) fn group_repeatable_annotations(
    annotations: Vec<AnnotationDecl>,
    ctx: &ExtractContext<'_>,
) -> Vec<AnnotationDecl> {
    if annotations.len() < 2 || ctx.resolver.repeatable_containers.is_empty() {
        return annotations;
    }
    let mut result = Vec::new();
    let mut emitted: Vec<String> = Vec::new();
    for annotation in &annotations {
        let descriptor = &annotation.descriptor;
        if emitted.iter().any(|item| item == descriptor) {
            continue;
        }
        emitted.push(descriptor.clone());
        if let Some(container) = ctx.resolver.repeatable_containers.get(descriptor) {
            let matching: Vec<&AnnotationDecl> = annotations
                .iter()
                .filter(|item| &item.descriptor == descriptor)
                .collect();
            if matching.len() > 1 {
                let items = matching
                    .iter()
                    .map(|item| AnnotationValue::Annotation((*item).clone()))
                    .collect();
                result.push(AnnotationDecl {
                    descriptor: container.clone(),
                    values: alloc::vec![(String::from("value"), AnnotationValue::Array(items),)],
                });
                continue;
            }
        }
        result.push(annotation.clone());
    }
    result
}
pub(crate) fn has_deprecated_doc_comment(source: &str, offset: usize) -> bool {
    let bytes = source.as_bytes();
    let mut end = offset.min(bytes.len());
    loop {
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        if end >= 2 && bytes[end - 2] == b'*' && bytes[end - 1] == b'/' {
            let Some(start) = source[..end - 2].rfind("/*") else {
                return false;
            };
            let comment = &source[start..end];
            if comment.len() >= 5 && comment.starts_with("/**") {
                let content = &comment[3..comment.len() - 2];
                if javadoc_has_deprecated_tag(content) {
                    return true;
                }
            }
            end = start;
            continue;
        }
        // Skip a line comment immediately preceding the declaration.
        let line_start = source[..end].rfind('\n').map_or(0, |index| index + 1);
        let line = source[line_start..end].trim_start_matches([' ', '\t', '\x0c']);
        if line.starts_with("//") {
            end = line_start;
            continue;
        }
        return false;
    }
}
pub(crate) fn javadoc_has_deprecated_tag(content: &str) -> bool {
    for raw_line in content.split('\n') {
        let mut line = raw_line.trim_start_matches([' ', '\t', '\x0c']);
        if let Some(rest) = line.strip_prefix('*') {
            line = rest;
        }
        let line = line.trim_start_matches([' ', '\t', '\x0c']);
        if let Some(rest) = line.strip_prefix("@deprecated") {
            let ok = rest.chars().next().is_none_or(|ch| ch.is_whitespace());
            if ok {
                return true;
            }
        }
    }
    false
}
pub(crate) fn annotation_retention(resolver: &TypeResolver, internal: &str) -> u8 {
    if let Some(value) = resolver.annotation_retention.get(internal) {
        return *value;
    }
    match internal {
        "java/lang/Override"
        | "java/lang/SuppressWarnings"
        | "java/lang/Native"
        | "jdk/internal/vm/annotation/ForceInline"
        | "jdk/internal/vm/annotation/DontInline" => 0,
        _ => 2,
    }
}
