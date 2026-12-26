use alloc::string::String;
use alloc::vec::Vec;

use crate::lexer::{LexToken, lex};
use crate::{SyntaxElement, SyntaxKind, SyntaxNode, TextRange};

mod compilation;
mod cursor;
mod declarations;
mod expressions;
mod flow;
mod lookahead;
mod members;
mod params;
mod primary;
mod scan;
mod statements;
mod types;
mod unary;

/// A syntax error recovered by the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub message: String,
    pub range: TextRange,
}

impl SyntaxError {
    #[must_use]
    pub fn new(message: impl Into<String>, range: TextRange) -> Self {
        Self {
            message: message.into(),
            range,
        }
    }
}

/// Result of parsing a Java source file into a lossless concrete syntax tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parse {
    root: SyntaxNode,
    errors: Vec<SyntaxError>,
}

impl Parse {
    #[must_use]
    pub const fn root(&self) -> &SyntaxNode {
        &self.root
    }

    #[must_use]
    pub fn syntax(&self) -> SyntaxNode {
        self.root.clone()
    }

    #[must_use]
    pub fn into_syntax(self) -> SyntaxNode {
        self.root
    }

    #[must_use]
    pub fn errors(&self) -> &[SyntaxError] {
        &self.errors
    }

    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    #[must_use]
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Parse Java source into a lossless CST.
#[must_use]
pub fn parse(src: &str) -> Parse {
    let tokens = lex(src);
    let mut parser = Parser {
        src,
        tokens,
        pos: 0,
        frames: Vec::new(),
        root: None,
        errors: Vec::new(),
    };
    parser.start_node(SyntaxKind::CompilationUnit);
    parser.parse_compilation_unit();
    while !parser.at_eof() {
        parser.error_bump("unexpected token");
    }
    parser.drain_trivia();
    parser.finish_node();
    let root = parser.root.unwrap_or_else(|| {
        SyntaxNode::new(
            SyntaxKind::CompilationUnit,
            Vec::new(),
            TextRange::new(0, src.len()),
        )
    });
    Parse {
        root,
        errors: parser.errors,
    }
}

struct Frame {
    kind: SyntaxKind,
    start: usize,
    children: Vec<SyntaxElement>,
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<LexToken>,
    pos: usize,
    frames: Vec<Frame>,
    root: Option<SyntaxNode>,
    errors: Vec<SyntaxError>,
}
