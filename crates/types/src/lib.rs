//! Minimal, `no_std` Java type inference built on top of `sprocket-cst`.
//!
//! This is intentionally a small, conservative inference engine: it resolves
//! primitives, arrays, strings, locally declared classes, fields, methods,
//! parameters, and local variables, and reports clear type errors while
//! treating unknown external types as compatible to avoid false positives.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod checker;
mod diagnostic;
mod helpers;
mod ty;

pub use diagnostic::{InferResult, TypeError};
pub use ty::Ty;

use alloc::vec::Vec;

use sprocket_cst::{SyntaxNode, parse};

/// Infer types for a parsed Java source string.
#[must_use]
pub fn infer_source(source: &str) -> InferResult {
    let parsed = parse(source);
    infer(&parsed.syntax())
}

/// Infer types for a CST node (usually a `CompilationUnit`).
#[must_use]
pub fn infer(root: &SyntaxNode) -> InferResult {
    checker::infer(root)
}

/// Convenience helper returning only diagnostics.
#[must_use]
pub fn check(root: &SyntaxNode) -> Vec<TypeError> {
    infer(root).diagnostics
}
