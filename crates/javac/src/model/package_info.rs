use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn add_package_info(
    root: &SyntaxNode,
    source_name: &str,
    source_text: &str,
    resolver: &TypeResolver,
    lines: &LineMap,
    errors: &mut Vec<ModelError>,
    package_name: &str,
    source_file: &str,
    classes: &mut Vec<ClassDecl>,
) {
    let is_package_info = source_file == "package-info.java";
    let package_has_annotations = !root.children_nodes(SyntaxKind::Annotation).is_empty();
    if is_package_info
        && package_has_annotations
        && let Some(package_node) = root.child_node(SyntaxKind::PackageDecl)
    {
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
        let mut visible = Vec::new();
        let mut invisible = Vec::new();
        for annotation in root.children_nodes(SyntaxKind::Annotation) {
            if let Some(decl) = extract_annotation_decl(&annotation, &mut ctx) {
                let internal = decl
                    .descriptor
                    .strip_prefix('L')
                    .and_then(|text| text.strip_suffix(';'))
                    .unwrap_or(&decl.descriptor)
                    .to_string();
                match annotation_retention(ctx.resolver, &internal) {
                    0 => {}
                    1 => invisible.push(decl),
                    _ => visible.push(decl),
                }
            }
        }
        let prefix = if package_name.is_empty() {
            String::new()
        } else {
            format!("{}/", package_name.replace('.', "/"))
        };
        let internal_name = format!("{prefix}package-info");
        let line = ctx.lines.line(package_node.range().start());
        classes.push(ClassDecl {
            name: "package-info".into(),
            internal_name,
            flags: ACC_INTERFACE | ACC_ABSTRACT | ACC_SYNTHETIC,
            super_name: "java/lang/Object".into(),
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            static_init: Vec::new(),
            instance_init: Vec::new(),
            line,
            start_line: line,
            source_file: source_file.to_string(),
            package: ctx.resolver.package.clone(),
            imports: ctx.resolver.imports.clone(),
            wildcard_imports: ctx.resolver.wildcard_imports.clone(),
            declared: ctx.resolver.declared.clone(),
            static_imports: ctx.resolver.static_imports.clone(),
            static_wildcard_imports: ctx.resolver.static_wildcard_imports.clone(),
            signature: None,
            is_sealed: false,
            permitted_subclasses: Vec::new(),
            annotations: visible,
            invisible_annotations: invisible,
            deprecated: false,
            outer: None,
            outer_field: None,
            needs_outer_field: false,
            inner_name: None,
            inner_flags: 0,
            nest_host: None,
            nest_members: Vec::new(),
            enum_constants: Vec::new(),
            has_assertions: false,
            assertions_disabled_owner: None,
            assertions_status_class: None,
            is_local: false,
            enclosing_method: None,
            enum_switch_maps: Vec::new(),
            captured_vars: Vec::new(),
            local_constants: BTreeMap::new(),
        });
    }
}
