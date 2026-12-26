use super::*;

pub(crate) fn collect_type_names(
    root: &SyntaxNode,
    package: &str,
    declared: &mut BTreeMap<String, String>,
    meta: &mut BTreeMap<String, SourceTypeMeta>,
) {
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    for child in root.children() {
        let Some(node) = child.as_node() else {
            continue;
        };
        if node.kind() == SyntaxKind::TypeDecl {
            collect_type_decl_names(node, &prefix, "", false, declared, meta);
        }
    }
}
pub(crate) fn collect_type_decl_names(
    node: &SyntaxNode,
    prefix: &str,
    source_path: &str,
    parent_is_interface: bool,
    declared: &mut BTreeMap<String, String>,
    meta: &mut BTreeMap<String, SourceTypeMeta>,
) {
    let Some(concrete) = node.first_child_node() else {
        return;
    };
    if !matches!(
        concrete.kind(),
        SyntaxKind::ClassDecl
            | SyntaxKind::InterfaceDecl
            | SyntaxKind::EnumDecl
            | SyntaxKind::RecordDecl
            | SyntaxKind::AnnotationTypeDecl
    ) {
        return;
    }
    let Some(name) = concrete.child_token(SyntaxKind::Ident) else {
        return;
    };
    let simple = name.text().to_string();
    let internal = if source_path.is_empty() {
        format!("{prefix}{simple}")
    } else {
        format!("{prefix}{}${simple}", source_path.replace('.', "$"))
    };
    if source_path.is_empty() {
        declared.insert(simple.clone(), internal.clone());
    } else {
        declared
            .entry(simple.clone())
            .or_insert_with(|| internal.clone());
        declared.insert(format!("{source_path}.{simple}"), internal.clone());
    }
    let modifiers = parse_modifiers(concrete);
    let kind_static = matches!(
        concrete.kind(),
        SyntaxKind::InterfaceDecl
            | SyntaxKind::AnnotationTypeDecl
            | SyntaxKind::EnumDecl
            | SyntaxKind::RecordDecl
    );
    let static_nested =
        source_path.is_empty() || parent_is_interface || kind_static || modifiers & ACC_STATIC != 0;
    let mut type_params = Vec::new();
    if let Some(list) = concrete.child_node(SyntaxKind::TypeParamList) {
        for param in list.children_nodes(SyntaxKind::TypeParam) {
            if let Some(token) = param.child_token(SyntaxKind::Ident) {
                type_params.push(token.text().to_string());
            }
        }
    }
    meta.insert(
        internal.clone(),
        SourceTypeMeta {
            type_params,
            static_nested,
        },
    );
    let body = concrete
        .child_node(SyntaxKind::ClassBody)
        .or_else(|| concrete.child_node(SyntaxKind::EnumBody));
    let Some(body) = body else {
        return;
    };
    let next_path = if source_path.is_empty() {
        simple
    } else {
        format!("{source_path}.{simple}")
    };
    let is_interface = matches!(
        concrete.kind(),
        SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl
    );
    for member in body.children_nodes(SyntaxKind::Member) {
        if let Some(member_node) = member.first_child_node()
            && member_node.kind() == SyntaxKind::TypeDecl
        {
            collect_type_decl_names(
                member_node,
                prefix,
                &next_path,
                is_interface,
                declared,
                meta,
            );
        }
    }
}
pub(crate) struct NestedOuter {
    pub(crate) internal: String,
    pub(crate) depth: u32,
    pub(crate) this_level: u32,
    pub(crate) nest_root: String,
    pub(crate) parent_is_interface: bool,
    pub(crate) local: bool,
    pub(crate) local_index: usize,
    pub(crate) enclosing_method: Option<(String, String)>,
    pub(crate) enclosing_static: bool,
    pub(crate) no_outer_this: bool,
}
pub(crate) fn list_nested_order(parent: &str, nested: &[ClassDecl], out: &mut Vec<String>) {
    let mut members: Vec<usize> = nested
        .iter()
        .enumerate()
        .filter(|(_, child)| !child.is_local && child.outer.as_deref() == Some(parent))
        .map(|(index, _)| index)
        .collect();
    members.reverse();
    for index in members {
        let child = &nested[index];
        out.push(child.internal_name.clone());
        list_nested_order(&child.internal_name, nested, out);
    }
    let mut locals: Vec<usize> = nested
        .iter()
        .enumerate()
        .filter(|(_, child)| child.is_local && child.outer.as_deref() == Some(parent))
        .map(|(index, _)| index)
        .collect();
    locals.reverse();
    for index in locals {
        let child = &nested[index];
        out.push(child.internal_name.clone());
        list_nested_order(&child.internal_name, nested, out);
    }
}
