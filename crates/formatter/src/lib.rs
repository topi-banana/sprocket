//! Minimal `no_std` Java formatter over the shared Sprocket CST.
//!
//! Formatting is lossless with respect to comments and literals: tokens are
//! re-spaced and re-indented from the concrete syntax tree, while comments,
//! string text, and other token contents are preserved verbatim.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod comments;
mod config;
mod delimiters;
mod output;
mod spacing;
mod tokens;

pub use config::FormatterConfig;

use alloc::string::String;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange, parse};

use output::Formatter;

/// Parse and format Java source.
#[must_use]
pub fn format_source(source: &str, config: &FormatterConfig) -> String {
    let parsed = parse(source);
    format_node(parsed.root(), config)
}

/// Format Java source with the default configuration.
#[must_use]
pub fn format_source_default(source: &str) -> String {
    format_source(source, &FormatterConfig::default())
}

/// Format an existing CST node.
#[must_use]
pub fn format_node(root: &SyntaxNode, config: &FormatterConfig) -> String {
    let tokens: Vec<&SyntaxToken> = root
        .descendant_tokens()
        .filter(|token| token.kind() != SyntaxKind::Whitespace)
        .collect();
    let generic_ranges = collect_generic_ranges(root);
    let mut formatter = Formatter::new(config);
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let next = tokens.get(index + 1).copied();
        formatter.format_token(token, next, &generic_ranges);
        index += 1;
    }
    formatter.finish()
}

#[must_use]
pub fn is_formatted(source: &str, config: &FormatterConfig) -> bool {
    format_source(source, config) == source
}

fn collect_generic_ranges(root: &SyntaxNode) -> Vec<TextRange> {
    root.descendants()
        .filter(|node| {
            matches!(
                node.kind(),
                SyntaxKind::TypeArgs | SyntaxKind::TypeParamList
            )
        })
        .map(SyntaxNode::range)
        .collect()
}
