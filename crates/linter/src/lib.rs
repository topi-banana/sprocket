//! Minimal `no_std` Java linter built on `sprocket-cst` and the shared
//! semantic frontend exposed by `sprocket-types`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod config;
mod diagnostic;
mod rules;

pub use config::{LintLevel, LinterConfig, Nullability, NullabilityRule, P, Rule};
pub use diagnostic::{LintDiagnostic, Severity, render_diagnostic};

use alloc::vec::Vec;

use sprocket_cst::SyntaxNode;
use sprocket_types::{Analysis, FileId, Workspace};

use diagnostic::sort_diagnostics;

/// Lint Java source text.
#[must_use]
pub fn lint_source(source: &str, config: &LinterConfig) -> Vec<LintDiagnostic> {
    let analysis = Analysis::from_source(source);
    lint_analysis(&analysis, FileId(0), config)
}

/// Lint an existing CST node.
#[must_use]
pub fn lint_node(root: &SyntaxNode, config: &LinterConfig) -> Vec<LintDiagnostic> {
    let analysis = Analysis::from_syntax(root);
    lint_analysis(&analysis, FileId(0), config)
}

/// Lint a workspace, returning diagnostics for every source file.
#[must_use]
pub fn lint_workspace(workspace: &Workspace, config: &LinterConfig) -> Vec<LintDiagnostic> {
    let analysis = workspace.analyze();
    let mut diagnostics = Vec::new();
    for file in analysis.files() {
        diagnostics.extend(lint_analysis(&analysis, file.id, config));
    }
    sort_diagnostics(&mut diagnostics);
    diagnostics
}

/// Lint one file of a precomputed semantic analysis.
///
/// This lets an editor reuse a single [`Analysis`] for diagnostics, hover,
/// and completion. Both semantic and syntax diagnostics are included.
#[must_use]
pub fn lint_analysis(
    analysis: &Analysis,
    file: FileId,
    config: &LinterConfig,
) -> Vec<LintDiagnostic> {
    let mut diagnostics = Vec::new();
    if let Some(root) = analysis.root(file) {
        if config.empty_block {
            rules::check_empty_blocks(root, &mut diagnostics);
        }
        if config.naming {
            rules::check_naming(root, &mut diagnostics);
        }
    }
    if config.unused_variables {
        rules::check_unused_variables(analysis, file, &mut diagnostics);
    }
    rules::check_nullability(
        analysis,
        file,
        config.nullability,
        config.nullability_level,
        &mut diagnostics,
    );
    if config.type_errors {
        for (entry_file, error) in analysis.diagnostics() {
            if entry_file == file {
                diagnostics.push(LintDiagnostic::new(
                    "type",
                    error.message.clone(),
                    error.range,
                    Severity::Error,
                ));
            }
        }
    }
    for error in analysis.syntax_diagnostics_in_file(file) {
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
