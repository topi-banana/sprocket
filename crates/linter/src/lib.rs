//! Minimal `no_std` Java linter built on `sprocket-cst` and `sprocket-types`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange, parse};

/// Minimal linter configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinterConfig {
    pub unused_variables: bool,
    pub empty_block: bool,
    pub naming: bool,
    pub type_errors: bool,
}

impl Default for LinterConfig {
    fn default() -> Self {
        Self {
            unused_variables: true,
            empty_block: true,
            naming: true,
            type_errors: true,
        }
    }
}

/// Diagnostic severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// A lint diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintDiagnostic {
    pub rule: &'static str,
    pub message: String,
    pub range: TextRange,
    pub severity: Severity,
}

impl LintDiagnostic {
    fn new(rule: &'static str, message: String, range: TextRange, severity: Severity) -> Self {
        Self {
            rule,
            message,
            range,
            severity,
        }
    }
}

/// Lint Java source text.
#[must_use]
pub fn lint_source(source: &str, config: &LinterConfig) -> Vec<LintDiagnostic> {
    let parsed = parse(source);
    let mut diagnostics = lint_node(parsed.root(), config);
    for error in parsed.errors() {
        diagnostics.push(LintDiagnostic::new(
            "syntax",
            error.message.clone(),
            error.range,
            Severity::Error,
        ));
    }
    sort_diagnostics(&mut diagnostics);
    diagnostics
}

/// Lint an existing CST node.
#[must_use]
pub fn lint_node(root: &SyntaxNode, config: &LinterConfig) -> Vec<LintDiagnostic> {
    let mut diagnostics = Vec::new();
    if config.empty_block {
        check_empty_blocks(root, &mut diagnostics);
    }
    if config.naming {
        check_naming(root, &mut diagnostics);
    }
    if config.unused_variables {
        check_unused_variables(root, &mut diagnostics);
    }
    if config.type_errors {
        let inferred = sprocket_types::infer(root);
        for error in inferred.diagnostics {
            diagnostics.push(LintDiagnostic::new(
                "type",
                error.message,
                error.range,
                Severity::Error,
            ));
        }
    }
    sort_diagnostics(&mut diagnostics);
    diagnostics
}

fn sort_diagnostics(diagnostics: &mut [LintDiagnostic]) {
    diagnostics.sort_by(|left, right| {
        left.range
            .start()
            .cmp(&right.range.start())
            .then_with(|| left.rule.cmp(right.rule))
    });
}

fn check_empty_blocks(root: &SyntaxNode, diagnostics: &mut Vec<LintDiagnostic>) {
    for node in root.descendants() {
        if node.kind() != SyntaxKind::Block {
            continue;
        }
        let has_content = node.children().iter().any(|child| match child {
            sprocket_cst::SyntaxElement::Node(child) => child.kind() != SyntaxKind::Error,
            sprocket_cst::SyntaxElement::Token(_) => false,
        });
        if !has_content {
            diagnostics.push(LintDiagnostic::new(
                "empty-block",
                "empty block".into(),
                node.range(),
                Severity::Warning,
            ));
        }
    }
}

fn check_naming(root: &SyntaxNode, diagnostics: &mut Vec<LintDiagnostic>) {
    for node in root.descendants() {
        match node.kind() {
            SyntaxKind::TypeDecl => {
                let Some(concrete) = node.first_child_node() else {
                    continue;
                };
                if !matches!(
                    concrete.kind(),
                    SyntaxKind::ClassDecl
                        | SyntaxKind::InterfaceDecl
                        | SyntaxKind::EnumDecl
                        | SyntaxKind::RecordDecl
                        | SyntaxKind::AnnotationTypeDecl
                ) {
                    continue;
                }
                if let Some(token) = concrete.child_token(SyntaxKind::Ident) {
                    let name = token.text();
                    if !is_pascal_case(name) {
                        diagnostics.push(LintDiagnostic::new(
                            "naming",
                            format!("type name `{name}` should use UpperCamelCase"),
                            token.range(),
                            Severity::Warning,
                        ));
                    }
                }
            }
            SyntaxKind::MethodDecl => {
                if let Some(token) = node.child_token(SyntaxKind::Ident) {
                    let name = token.text();
                    if !is_lower_camel_case(name) {
                        diagnostics.push(LintDiagnostic::new(
                            "naming",
                            format!("method name `{name}` should use lowerCamelCase"),
                            token.range(),
                            Severity::Warning,
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn is_pascal_case(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_uppercase() && !name.contains('_')
}

fn is_lower_camel_case(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_lowercase() && !name.contains('_')
}

fn check_unused_variables(root: &SyntaxNode, diagnostics: &mut Vec<LintDiagnostic>) {
    for node in root.descendants() {
        if !matches!(
            node.kind(),
            SyntaxKind::MethodDecl | SyntaxKind::ConstructorDecl | SyntaxKind::InitializerBlock
        ) {
            continue;
        }
        let Some(body) = node.child_node(SyntaxKind::Block) else {
            continue;
        };
        let mut declarations: BTreeMap<String, TextRange> = BTreeMap::new();
        collect_local_declarations(&body, &mut declarations);
        let mut used: BTreeMap<String, usize> = BTreeMap::new();
        for descendant in body.descendants() {
            if descendant.kind() == SyntaxKind::NameExpr {
                if let Some(token) = descendant.child_token(SyntaxKind::Ident) {
                    *used.entry(token.text().to_string()).or_default() += 1;
                }
            }
            if descendant.kind() == SyntaxKind::FieldAccessExpr {
                // `this.field` is not a local usage, only the receiver is; the
                // member token is a direct child of FieldAccessExpr.
                // NameExpr descendants are already counted above.
            }
        }
        for (name, range) in declarations {
            if name.starts_with('_') || used.contains_key(&name) {
                continue;
            }
            diagnostics.push(LintDiagnostic::new(
                "unused-variable",
                format!("variable `{name}` is never used"),
                range,
                Severity::Warning,
            ));
        }
    }
}

fn collect_local_declarations(node: &SyntaxNode, out: &mut BTreeMap<String, TextRange>) {
    for child in node.children() {
        let Some(child) = child.as_node() else {
            continue;
        };
        match child.kind() {
            SyntaxKind::LocalVarDeclStmt | SyntaxKind::LocalVarDeclNoSemi => {
                if let Some(decls) = child.child_node(SyntaxKind::VarDeclList) {
                    for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
                        if let Some(token) = declarator.child_token(SyntaxKind::Ident) {
                            out.insert(token.text().to_string(), token.range());
                        }
                    }
                }
            }
            SyntaxKind::EnhancedForStmt => {
                if let Some(token) = child.child_token(SyntaxKind::Ident) {
                    out.insert(token.text().to_string(), token.range());
                }
            }
            SyntaxKind::CatchClause => {
                if let Some(token) = child.child_token(SyntaxKind::Ident) {
                    out.insert(token.text().to_string(), token.range());
                }
            }
            _ => {}
        }
        // Do not descend into nested type/method declarations, but do descend
        // into statements, blocks, loops, and expressions.
        if !matches!(
            child.kind(),
            SyntaxKind::MethodDecl
                | SyntaxKind::ConstructorDecl
                | SyntaxKind::TypeDecl
                | SyntaxKind::ClassDecl
        ) {
            collect_local_declarations(child, out);
        }
    }
}

/// Format a diagnostic with rule and severity for CLI output.
#[must_use]
pub fn render_diagnostic(diagnostic: &LintDiagnostic) -> String {
    let severity = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    };
    format!(
        "{}:{}-{}: {}: {} [{}]",
        diagnostic.range.start(),
        diagnostic.range.start(),
        diagnostic.range.end(),
        severity,
        diagnostic.message,
        diagnostic.rule
    )
}

#[allow(dead_code)]
fn _token_helper(_: &SyntaxToken) {}
