//! `no_std` Java compiler producing OpenJDK-compatible class files.
//!
//! The compiler consumes the shared `sprocket-cst` concrete syntax tree and
//! emits class files whose bytes match OpenJDK `javac` output for the supported
//! Java subset (classes, fields, constructors, methods, control flow, method
//! calls, arithmetic, strings, and basic object operations).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod classfile;
mod codegen;
mod generic;
mod jdk_generic;
mod jdk_lookup;
mod jdk_table;
mod model;
mod pool;
mod program;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, parse};

use model::{
    LineMap, ModelError, TypeResolver, collect_type_names, extract_compilation_unit,
    non_trivia_text,
};
use program::Program;

/// Options controlling class file generation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompileOptions {
    /// Java release number (for example `17` or `21`), or `None` for the
    /// current JDK 27 class file version.
    pub release: Option<u32>,
    /// Emit `LocalVariableTable` attributes (javac `-g`).
    pub debug_info: bool,
    /// Emit `MethodParameters` attributes (javac `-parameters`).
    pub parameters: bool,
}

impl CompileOptions {
    #[must_use]
    pub const fn major_version(&self) -> u16 {
        match self.release {
            None => 71,
            Some(8) => 52,
            Some(release) if release >= 9 => (release + 44) as u16,
            Some(release) => (release + 44) as u16,
        }
    }
}

/// A Java source file.
#[derive(Debug, Clone)]
pub struct Source {
    pub name: String,
    pub text: String,
}

impl Source {
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
        }
    }
}

/// A generated class file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassFile {
    /// Internal class name such as `demo/Calc`.
    pub internal_name: String,
    /// Raw class file bytes.
    pub bytes: Vec<u8>,
}

impl ClassFile {
    /// Relative path of this class file (`demo/Calc.class`).
    #[must_use]
    pub fn path(&self) -> String {
        alloc::format!("{}.class", self.internal_name)
    }
}

/// A compiler diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileDiagnostic {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// Result of compiling one or more sources.
#[derive(Debug, Clone, Default)]
pub struct CompileResult {
    pub classes: Vec<ClassFile>,
    pub diagnostics: Vec<CompileDiagnostic>,
}

impl CompileResult {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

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

fn java_hex_digit(ch: char) -> Option<u32> {
    if let Some(digit) = ch.to_digit(16) {
        return Some(digit);
    }
    let code = ch as u32;
    match code {
        0xFF10..=0xFF19 => Some(code - 0xFF10),
        0xFF21..=0xFF3A => Some(code - 0xFF21 + 10),
        0xFF41..=0xFF5A => Some(code - 0xFF41 + 10),
        _ => None,
    }
}

fn decode_unicode_escapes(source: &str) -> (String, Vec<u32>) {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut mapped: Vec<u32> = Vec::with_capacity(source.len() + 1);
    let mut line = 1u32;
    let push_char = |out: &mut String, mapped: &mut Vec<u32>, ch: char, line: u32| {
        out.push(ch);
        for _ in 0..ch.len_utf8() {
            mapped.push(line);
        }
    };
    let mut index = 0usize;
    let mut was_backslash = false;
    let mut was_unicode_escape = false;
    while index < chars.len() {
        let raw = chars[index];
        let mut character = raw;
        let mut width = 1usize;
        if raw == '\\' && (!was_backslash || was_unicode_escape) {
            let start = index + 1;
            let mut p = start;
            while p < chars.len() && chars[p] == 'u' {
                p += 1;
            }
            if p == start {
                character = '\\';
                width = 1;
                was_unicode_escape = false;
                was_backslash = !was_backslash;
            } else {
                let mut code = 0u32;
                let mut valid = true;
                for offset in 0..4 {
                    let Some(ch) = chars.get(p + offset).copied() else {
                        valid = false;
                        break;
                    };
                    let Some(digit) = java_hex_digit(ch) else {
                        valid = false;
                        break;
                    };
                    code = (code << 4) | digit;
                }
                if valid {
                    character = char::from_u32(code).unwrap_or('\u{FFFD}');
                    width = p + 4 - index;
                    let old_was_backslash = was_backslash;
                    was_unicode_escape = true;
                    was_backslash = character == '\\' && !old_was_backslash;
                } else {
                    // Broken escape: treat the backslash literally.
                    character = '\\';
                    width = 1;
                    was_unicode_escape = false;
                    was_backslash = !was_backslash;
                }
            }
        } else {
            was_backslash = false;
            was_unicode_escape = false;
        }
        push_char(&mut out, &mut mapped, character, line);
        if width == 1 && character == '\n' {
            line += 1;
        }
        index += width;
    }
    mapped.push(line);
    (out, mapped)
}

fn package_name(root: &SyntaxNode) -> String {
    root.child_node(SyntaxKind::PackageDecl)
        .and_then(|package| package.child_node(SyntaxKind::QualifiedName))
        .map_or_else(String::new, |name| non_trivia_text(&name))
}

fn normalize_import_path(dotted: &str, declared: &BTreeMap<String, String>) -> String {
    if let Some(internal) = declared.get(dotted) {
        return internal.clone();
    }
    let naive = dotted.replace('.', "/");
    if crate::jdk_lookup::class_exists(&naive) || declared.values().any(|value| value == &naive) {
        return naive;
    }
    let parts: Vec<&str> = dotted.split('.').collect();
    if let Some(position) = parts
        .iter()
        .position(|part| part.chars().next().is_some_and(char::is_uppercase))
    {
        let package_part = parts[..position].join("/");
        let type_part = parts[position..].join("$");
        let candidate = if package_part.is_empty() {
            type_part
        } else {
            format!("{package_part}/{type_part}")
        };
        if crate::jdk_lookup::class_exists(&candidate)
            || declared.values().any(|value| value == &candidate)
        {
            return candidate;
        }
    }
    naive
}

fn collect_imports(
    root: &SyntaxNode,
    resolver: &mut TypeResolver,
    declared: &BTreeMap<String, String>,
) {
    for import in root.children_nodes(SyntaxKind::ImportDecl) {
        let Some(path) = import.child_node(SyntaxKind::ImportPath) else {
            continue;
        };
        let text = non_trivia_text(&path);
        let is_static = import.child_token(SyntaxKind::KwStatic).is_some();
        if is_static {
            if let Some(prefix) = text.strip_suffix(".*") {
                resolver
                    .static_wildcard_imports
                    .push(normalize_import_path(prefix, declared));
            } else if let Some((owner, simple)) = text.rsplit_once('.') {
                resolver
                    .static_imports
                    .insert(simple.to_string(), normalize_import_path(owner, declared));
            }
            continue;
        }
        if let Some(prefix) = text.strip_suffix(".*") {
            resolver.wildcard_imports.push(prefix.to_string());
        } else if let Some((_, simple)) = text.rsplit_once('.') {
            resolver
                .imports
                .insert(simple.to_string(), normalize_import_path(&text, declared));
        } else {
            let normalized = normalize_import_path(&text, declared);
            resolver.imports.insert(text.clone(), normalized);
        }
    }
}

#[allow(dead_code)]
fn _unused_model_helpers(_: &dyn core::fmt::Debug) {}
