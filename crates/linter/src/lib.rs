//! Minimal `no_std` Java linter built on `sprocket-cst` and `sprocket-types`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod config;
mod diagnostic;
mod rules;

pub use config::LinterConfig;
pub use diagnostic::{LintDiagnostic, Severity, render_diagnostic};

use alloc::vec::Vec;

use sprocket_cst::{SyntaxNode, parse};

use diagnostic::sort_diagnostics;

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
        rules::check_empty_blocks(root, &mut diagnostics);
    }
    if config.naming {
        rules::check_naming(root, &mut diagnostics);
    }
    if config.unused_variables {
        rules::check_unused_variables(root, &mut diagnostics);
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
