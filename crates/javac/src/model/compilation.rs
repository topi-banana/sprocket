use super::*;

pub(crate) fn extract_compilation_unit(
    root: &SyntaxNode,
    source_name: &str,
    source_text: &str,
    resolver: &TypeResolver,
    lines: &LineMap,
    errors: &mut Vec<ModelError>,
) -> Vec<ClassDecl> {
    let package_name = root
        .child_node(SyntaxKind::PackageDecl)
        .and_then(|package| package.child_node(SyntaxKind::QualifiedName))
        .map_or_else(String::new, |name| non_trivia_text(&name));
    let source_file = source_name
        .rsplit('/')
        .next()
        .unwrap_or(source_name)
        .to_string();
    let mut classes = Vec::new();
    for child in root.children() {
        let Some(node) = child.as_node() else {
            continue;
        };
        if node.kind() != SyntaxKind::TypeDecl {
            continue;
        }
        let Some(concrete) = node.first_child_node() else {
            continue;
        };
        if !matches!(
            concrete.kind(),
            SyntaxKind::ClassDecl
                | SyntaxKind::InterfaceDecl
                | SyntaxKind::AnnotationTypeDecl
                | SyntaxKind::EnumDecl
        ) {
            errors.push(ModelError {
                file: source_name.to_string(),
                line: lines.line(concrete.range().start()),
                column: 1,
                message: format!(
                    "unsupported type declaration `{:?}` (only classes and interfaces are supported)",
                    concrete.kind()
                ),
            });
            continue;
        }
        let mut ctx = ExtractContext {
            source_name,
            lines,
            resolver,
            errors,
            type_var_names: Vec::new(),
            type_var_erasures: BTreeMap::new(),
            source: source_text,
            current_class: String::new(),
            current_depth: 0,
            current_this_level: 0,
            current_nest_root: String::new(),
            current_method: None,
            local_class_counts: BTreeMap::new(),
            local_classes: Vec::new(),
            local_types: BTreeMap::new(),
            generic_enclosing_classes: BTreeSet::new(),
            type_supers: BTreeMap::new(),
            enclosing_type_args: BTreeMap::new(),
            class_stack: Vec::new(),
            in_ctor_prologue: false,
        };
        let mut nested = Vec::new();
        let extracted = match concrete.kind() {
            SyntaxKind::ClassDecl => extract_class(
                concrete,
                &package_name,
                &source_file,
                None,
                &mut ctx,
                &mut nested,
            ),
            SyntaxKind::EnumDecl => extract_enum(
                concrete,
                &package_name,
                &source_file,
                None,
                &mut ctx,
                &mut nested,
            ),
            _ => extract_interface(
                concrete,
                &package_name,
                &source_file,
                concrete.kind() == SyntaxKind::AnnotationTypeDecl,
                None,
                &mut ctx,
                &mut nested,
            ),
        };
        let local_classes = core::mem::take(&mut ctx.local_classes);
        nested.extend(local_classes);
        if let Some(mut class) = extracted {
            let mut members = Vec::new();
            list_nested_order(&class.internal_name, &nested, &mut members);
            class.nest_members = members;
            classes.push(class);
            classes.extend(nested);
        }
    }
    for index in 0..classes.len() {
        if classes[index].is_sealed && classes[index].permitted_subclasses.is_empty() {
            let target = classes[index].internal_name.clone();
            let mut permitted = Vec::new();
            for (other_index, other) in classes.iter().enumerate() {
                if other_index == index {
                    continue;
                }
                if other.super_name == target
                    || other
                        .interfaces
                        .iter()
                        .any(|interface| interface == &target)
                {
                    permitted.push(other.internal_name.clone());
                }
            }
            classes[index].permitted_subclasses = permitted;
        }
    }
    add_package_info(
        root,
        source_name,
        source_text,
        resolver,
        lines,
        errors,
        &package_name,
        &source_file,
        &mut classes,
    );
    add_interface_assertion_helpers(&mut classes);
    classes
}
