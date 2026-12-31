//! Shared `no_std` Java semantic layer.
//!
//! The crate hosts two complementary views over the same syntax and JDK
//! metadata:
//!
//! * [`model`], [`generic`], and [`analysis`] form the compiler-facing source
//!   model (declarations, expressions, statements, hierarchy, subtyping,
//!   overload resolution, and constant evaluation).
//! * [`ide`] is the tolerant, position-preserving semantic index used by the
//!   linter and language server (symbols, scopes, occurrences, references,
//!   and expression types).
//!
//! Both views share [`sprocket_jdk`] metadata and the [`model`] type system.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod analysis;
pub mod generic;
pub mod ide;
pub mod model;
pub mod source;
