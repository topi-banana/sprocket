//! Lossless Java concrete syntax tree.
//!
//! The syntax node and token kinds, as well as the typed AST wrappers in this
//! crate, are generated from `java.ungram` using the `ungrammar` crate. The
//! grammar file is the single source of truth shared by every Sprocket
//! analysis, formatting, linting, language-server, and compiler crate.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}
mod lexer;
mod parser;
mod tree;

pub use generated::*;
pub use lexer::{LexToken, lex};
pub use parser::{Parse, SyntaxError, parse};
pub use tree::{SyntaxElement, SyntaxNode, SyntaxToken, TextRange};
