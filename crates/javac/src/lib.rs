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
mod jdk_lookup;
mod jdk_table;
mod model;
mod pool;
mod program;

use alloc::collections::BTreeMap;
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
    let mut parsed = Vec::new();
    let mut diagnostics: Vec<CompileDiagnostic> = Vec::new();
    for source in sources {
        let decoded = decode_unicode_escapes(&source.text);
        let parse = parse(&decoded);
        let line_map = LineMap::new(&decoded);
        for error in parse.errors() {
            diagnostics.push(CompileDiagnostic {
                file: source.name.clone(),
                line: line_map.line(error.range.start()),
                column: 1,
                message: error.message.clone(),
            });
        }
        parsed.push((source, decoded, parse, line_map));
    }

    // Collect all declared top-level class names across sources so that type
    // references resolve across compilation units.
    let mut declared = BTreeMap::new();
    for (_, _, parse, _) in &parsed {
        let package = package_name(parse.root());
        collect_type_names(parse.root(), &package, &mut declared);
    }

    let mut all_classes = Vec::new();
    for (source, decoded, parse, line_map) in &parsed {
        let root = parse.root();
        let package = package_name(root);
        let mut resolver = TypeResolver::new();
        resolver.package = package;
        resolver.declared = declared.clone();
        collect_imports(root, &mut resolver);
        resolver.annotation_retention = model::collect_annotation_retentions(root, &resolver);
        resolver.array_annotation_elements =
            model::collect_array_annotation_elements(root, &resolver);
        resolver.interface_types = model::collect_interface_types(root, &resolver);
        resolver.repeatable_containers = model::collect_repeatable_containers(root, &resolver);
        let mut model_errors: Vec<ModelError> = Vec::new();
        let classes = extract_compilation_unit(
            root,
            &source.name,
            decoded,
            &resolver,
            line_map,
            &mut model_errors,
        );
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

    let program = Program::new(all_classes);
    let mut classes = Vec::with_capacity(program.classes.len());
    for class in &program.classes {
        let bytes = classfile::compile_class(&program, class, options);
        classes.push(ClassFile {
            internal_name: class.internal_name.clone(),
            bytes,
        });
    }
    CompileResult {
        classes,
        diagnostics,
    }
}

fn decode_unicode_escapes(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '\\' {
            let mut run_end = index;
            while run_end < chars.len() && chars[run_end] == '\\' {
                run_end += 1;
            }
            let run = run_end - index;
            let mut following = run_end;
            let mut escaped = false;
            if run % 2 == 1 && following < chars.len() && chars[following] == 'u' {
                while following < chars.len() && chars[following] == 'u' {
                    following += 1;
                }
                if following + 4 <= chars.len()
                    && chars[following..following + 4]
                        .iter()
                        .all(|ch| ch.is_ascii_hexdigit())
                {
                    let hex: String = chars[following..following + 4].iter().collect();
                    if let Ok(value) = u32::from_str_radix(&hex, 16)
                        && let Some(decoded) = char::from_u32(value)
                    {
                        for _ in 0..run - 1 {
                            out.push('\\');
                        }
                        out.push(decoded);
                        index = following + 4;
                        escaped = true;
                    }
                }
            }
            if escaped {
                continue;
            }
            for _ in 0..run {
                out.push('\\');
            }
            index = run_end;
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

fn package_name(root: &SyntaxNode) -> String {
    root.child_node(SyntaxKind::PackageDecl)
        .and_then(|package| package.child_node(SyntaxKind::QualifiedName))
        .map_or_else(String::new, |name| non_trivia_text(&name))
}

fn collect_imports(root: &SyntaxNode, resolver: &mut TypeResolver) {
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
                    .push(prefix.replace('.', "/"));
            } else if let Some((owner, simple)) = text.rsplit_once('.') {
                resolver
                    .static_imports
                    .insert(simple.to_string(), owner.replace('.', "/"));
            }
            continue;
        }
        if let Some(prefix) = text.strip_suffix(".*") {
            resolver.wildcard_imports.push(prefix.to_string());
        } else if let Some((_, simple)) = text.rsplit_once('.') {
            resolver.imports.insert(simple.to_string(), text.clone());
        } else {
            resolver.imports.insert(text.clone(), text);
        }
    }
}

#[allow(dead_code)]
fn _unused_model_helpers(_: &dyn core::fmt::Debug) {}
