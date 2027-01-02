//! Shared semantic facade for Java tooling.
//!
//! This crate exposes the tolerant semantic model from
//! [`sprocket_semantic::ide`] together with the historical lightweight
//! inference helpers (`infer_source`, `infer`, `check`, `InferResult`) so
//! existing callers keep working while linters and language servers move to the
//! richer symbol, scope, occurrence, and workspace APIs.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod diagnostic;

pub use diagnostic::InferResult;
pub use sprocket_semantic::ide::{
    Analysis, Diagnostic as TypeError, ExpressionType, FileId, FileInfo, Modifiers, Occurrence,
    OccurrenceKind, Resolution, Scope, ScopeId, ScopeKind, SourceFile, Symbol, SymbolId,
    SymbolKind, Ty, Workspace,
};

use alloc::vec::Vec;

use sprocket_cst::SyntaxNode;

/// Infer types for a parsed Java source string.
#[must_use]
pub fn infer_source(source: &str) -> InferResult {
    InferResult::from_analysis(Analysis::from_source(source))
}

/// Infer types for a CST node (usually a `CompilationUnit`).
#[must_use]
pub fn infer(root: &SyntaxNode) -> InferResult {
    InferResult::from_analysis(Analysis::from_syntax(root))
}

/// Convenience helper returning only diagnostics.
#[must_use]
pub fn check(root: &SyntaxNode) -> Vec<TypeError> {
    infer(root).diagnostics
}
