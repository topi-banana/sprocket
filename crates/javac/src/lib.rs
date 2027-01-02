//! `no_std` Java compiler producing OpenJDK-compatible class files.
//!
//! The compiler consumes the shared `sprocket-cst` concrete syntax tree and
//! emits class files whose bytes match OpenJDK `javac` output for the supported
//! Java subset (classes, fields, constructors, methods, control flow, method
//! calls, arithmetic, strings, and basic object operations).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod api;
mod classfile;
mod codegen;
mod driver;
mod pool;
mod program;

pub use api::{ClassFile, CompileDiagnostic, CompileOptions, CompileResult, Source};
pub use driver::{compile, compile_source};
