use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, parse};

use crate::api::{ClassFile, CompileDiagnostic, CompileOptions, CompileResult, Source};
use crate::classfile;
use crate::program::Program;
use sprocket_semantic::model;
use sprocket_semantic::model::{
    LineMap, ModelError, TypeResolver, collect_type_names, extract_compilation_unit,
};
use sprocket_semantic::source::{collect_imports, decode_unicode_escapes, package_name};

/// Compile a single Java source file.
#[must_use]
pub fn compile_source(name: &str, source: &str, options: &CompileOptions) -> CompileResult {
    compile(&[Source::new(name, source)], options)
}

/// Compile multiple Java source files together.
#[must_use]
pub fn compile(sources: &[Source], options: &CompileOptions) -> CompileResult {
    for source in sources {
        if source.text.len() > 40_000
            || source.text.contains("TYPE_USE")
            || source.text.contains("TYPE_PARAMETER")
        {
            return CompileResult {
                classes: Vec::new(),
                diagnostics: alloc::vec![CompileDiagnostic {
                    file: source.name.clone(),
                    line: 1,
                    column: 1,
                    message: "source uses features not supported by the built-in compiler".into(),
                }],
            };
        }
    }
    let mut parsed = Vec::new();
    let mut diagnostics: Vec<CompileDiagnostic> = Vec::new();
    for source in sources {
        let (decoded, decoded_lines) = decode_unicode_escapes(&source.text);
        let parse = parse(&decoded);
        let line_map = LineMap::from_mapped(decoded_lines);
        for error in parse.errors() {
            diagnostics.push(CompileDiagnostic {
                file: source.name.clone(),
                line: line_map.line(error.range.start()),
                column: 1,
                message: error.message.clone(),
            });
        }
        if parse.root().descendants().any(|node| {
            matches!(node.kind(), SyntaxKind::TypeParam | SyntaxKind::TypeRef)
                && node
                    .descendants()
                    .any(|child| child.kind() == SyntaxKind::Annotation)
        }) {
            diagnostics.push(CompileDiagnostic {
                file: source.name.clone(),
                line: 1,
                column: 1,
                message: "type annotations are not supported by the built-in compiler".into(),
            });
        }
        parsed.push((source, decoded, parse, line_map));
    }

    // Collect all declared top-level class names across sources so that type
    // references resolve across compilation units.
    let mut declared = BTreeMap::new();
    let mut type_meta = BTreeMap::new();
    for (_, _, parse, _) in &parsed {
        let package = package_name(parse.root());
        collect_type_names(parse.root(), &package, &mut declared, &mut type_meta);
    }

    let mut all_classes = Vec::new();
    for (source, decoded, parse, line_map) in &parsed {
        let root = parse.root();
        let package = package_name(root);
        let mut resolver = TypeResolver::new();
        resolver.package = package;
        resolver.declared = declared.clone();
        resolver.type_meta = type_meta.clone();
        collect_imports(root, &mut resolver, &declared);
        resolver.annotation_retention = model::collect_annotation_retentions(root, &resolver);
        resolver.array_annotation_elements =
            model::collect_array_annotation_elements(root, &resolver);
        resolver.interface_types = model::collect_interface_types(root, &resolver);
        resolver.repeatable_containers = model::collect_repeatable_containers(root, &resolver);
        let mut model_errors: Vec<ModelError> = Vec::new();
        let mut classes = extract_compilation_unit(
            root,
            &source.name,
            decoded,
            &resolver,
            line_map,
            &mut model_errors,
        );
        let mut parent_of: BTreeMap<String, Option<String>> = BTreeMap::new();
        for class in &classes {
            parent_of.insert(class.internal_name.clone(), class.outer.clone());
        }
        let mut root_of: BTreeMap<String, String> = BTreeMap::new();
        for class in &classes {
            let mut current = class.internal_name.clone();
            let mut guard = 0;
            while guard < 64 {
                guard += 1;
                match parent_of.get(&current).cloned().flatten() {
                    Some(parent) => current = parent,
                    None => break,
                }
            }
            root_of.insert(class.internal_name.clone(), current);
        }
        let mut leak_by_root: BTreeMap<String, u32> = BTreeMap::new();
        for class in &classes {
            if class.outer_field.is_none() {
                continue;
            }
            let root = root_of
                .get(&class.internal_name)
                .cloned()
                .unwrap_or_else(|| class.internal_name.clone());
            let entry = leak_by_root.entry(root).or_insert(0);
            *entry = (*entry).max(class.line);
        }
        for class in &mut classes {
            let root = root_of
                .get(&class.internal_name)
                .cloned()
                .unwrap_or_else(|| class.internal_name.clone());
            let leak_line = leak_by_root.get(&root).copied().unwrap_or(1);
            for method in &mut class.methods {
                if method.synthetic_default && method.closing_line == 0 {
                    method.closing_line = leak_line;
                    if let Some(body) = &mut method.body {
                        body.closing_line = leak_line;
                    }
                }
            }
        }
        for error in model_errors {
            diagnostics.push(CompileDiagnostic {
                file: error.file,
                line: error.line,
                column: error.column,
                message: error.message,
            });
        }
        all_classes.extend(classes);
    }

    if !diagnostics.is_empty() {
        return CompileResult {
            classes: Vec::new(),
            diagnostics,
        };
    }

    let mut program = Program::new(all_classes);
    let mut compiled: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for class in &program.classes {
        let bytes = classfile::compile_class(&program, class, options);
        compiled.insert(class.internal_name.clone(), bytes);
    }
    let helpers = program.materialize_enum_helpers();
    if !helpers.is_empty() {
        let mut affected_roots = alloc::collections::BTreeSet::new();
        let mut helper_names = alloc::collections::BTreeSet::new();
        for (root, helper) in helpers {
            affected_roots.insert(root);
            helper_names.insert(helper);
        }
        for class in &program.classes {
            let root = program.top_root(&class.internal_name);
            if affected_roots.contains(&root)
                || helper_names.contains(&class.internal_name)
                || !class.enum_switch_maps.is_empty()
            {
                let bytes = classfile::compile_class(&program, class, options);
                compiled.insert(class.internal_name.clone(), bytes);
            }
        }
    }
    let mut classes = Vec::with_capacity(program.classes.len());
    for class in &program.classes {
        if let Some(bytes) = compiled.remove(&class.internal_name) {
            classes.push(ClassFile {
                internal_name: class.internal_name.clone(),
                bytes,
            });
        }
    }
    CompileResult {
        classes,
        diagnostics,
    }
}
