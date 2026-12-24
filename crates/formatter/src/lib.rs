//! Minimal `no_std` Java formatter over the shared Sprocket CST.
//!
//! Formatting is lossless with respect to comments and literals: tokens are
//! re-spaced and re-indented from the concrete syntax tree, while comments,
//! string text, and other token contents are preserved verbatim.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange, parse};

/// Minimal formatting configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatterConfig {
    /// Number of spaces per indentation level.
    pub indent_width: usize,
    /// Use tab characters for indentation instead of spaces.
    pub use_tabs: bool,
}

impl Default for FormatterConfig {
    fn default() -> Self {
        Self {
            indent_width: 4,
            use_tabs: false,
        }
    }
}

impl FormatterConfig {
    #[must_use]
    pub const fn new(indent_width: usize, use_tabs: bool) -> Self {
        Self {
            indent_width,
            use_tabs,
        }
    }
}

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
    let mut formatter = Formatter {
        config,
        out: String::new(),
        line_start: true,
        indent: 0,
        paren_depth: 0,
        prev_kind: None,
        prev_was_value: false,
        prev_was_unary: false,
    };
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        let next = tokens.get(index + 1).copied();
        formatter.format_token(token, next, &tokens, index, &generic_ranges);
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

struct Formatter<'a> {
    config: &'a FormatterConfig,
    out: String,
    line_start: bool,
    indent: usize,
    paren_depth: usize,
    prev_kind: Option<SyntaxKind>,
    prev_was_value: bool,
    prev_was_unary: bool,
}

impl Formatter<'_> {
    fn in_generics(&self, token: &SyntaxToken, ranges: &[TextRange]) -> bool {
        ranges
            .iter()
            .any(|range| range.contains(token.range().start()))
    }

    fn ensure_newline(&mut self) {
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.line_start = true;
    }

    fn write_indent(&mut self) {
        if self.line_start {
            if self.config.use_tabs {
                for _ in 0..self.indent {
                    self.out.push('\t');
                }
            } else {
                for _ in 0..self.indent * self.config.indent_width {
                    self.out.push(' ');
                }
            }
            self.line_start = false;
        }
    }

    fn space(&mut self) {
        if !self.line_start && !self.out.ends_with(' ') && !self.out.ends_with('\n') {
            self.out.push(' ');
        }
    }

    fn write(&mut self, text: &str) {
        self.write_indent();
        self.out.push_str(text);
    }

    fn needs_space_before(
        &self,
        kind: SyntaxKind,
        prev_kind: Option<SyntaxKind>,
        next_kind: Option<SyntaxKind>,
        in_generics: bool,
    ) -> bool {
        let Some(prev) = prev_kind else {
            return false;
        };
        if matches!(
            kind,
            SyntaxKind::Semi
                | SyntaxKind::Comma
                | SyntaxKind::RParen
                | SyntaxKind::RBracket
                | SyntaxKind::Dot
                | SyntaxKind::ColonColon
                | SyntaxKind::LBracket
                | SyntaxKind::PlusPlus
                | SyntaxKind::MinusMinus
                | SyntaxKind::Colon
        ) {
            return false;
        }
        if matches!(kind, SyntaxKind::LParen) {
            return matches!(
                prev,
                SyntaxKind::KwIf
                    | SyntaxKind::KwFor
                    | SyntaxKind::KwWhile
                    | SyntaxKind::KwSwitch
                    | SyntaxKind::KwCatch
                    | SyntaxKind::KwSynchronized
                    | SyntaxKind::KwTry
            );
        }
        if matches!(
            prev,
            SyntaxKind::LParen
                | SyntaxKind::LBracket
                | SyntaxKind::Dot
                | SyntaxKind::ColonColon
                | SyntaxKind::At
        ) {
            return false;
        }
        if in_generics && matches!(kind, SyntaxKind::Gt | SyntaxKind::Shr | SyntaxKind::Ushr) {
            return false;
        }
        if in_generics && matches!(prev, SyntaxKind::Lt) {
            return false;
        }
        // Unary operators bind tightly to their operand.
        if self.prev_was_unary {
            return false;
        }
        if matches!(
            kind,
            SyntaxKind::Plus
                | SyntaxKind::Minus
                | SyntaxKind::Star
                | SyntaxKind::Slash
                | SyntaxKind::Percent
                | SyntaxKind::Amp
                | SyntaxKind::Pipe
                | SyntaxKind::Caret
                | SyntaxKind::Bang
                | SyntaxKind::Tilde
                | SyntaxKind::Eq
                | SyntaxKind::EqEq
                | SyntaxKind::BangEq
                | SyntaxKind::Lt
                | SyntaxKind::Gt
                | SyntaxKind::LtEq
                | SyntaxKind::GtEq
                | SyntaxKind::AmpAmp
                | SyntaxKind::PipePipe
                | SyntaxKind::Shl
                | SyntaxKind::Shr
                | SyntaxKind::Ushr
                | SyntaxKind::PlusEq
                | SyntaxKind::MinusEq
                | SyntaxKind::StarEq
                | SyntaxKind::SlashEq
                | SyntaxKind::PercentEq
                | SyntaxKind::AmpEq
                | SyntaxKind::PipeEq
                | SyntaxKind::CaretEq
                | SyntaxKind::ShlEq
                | SyntaxKind::ShrEq
                | SyntaxKind::UshrEq
                | SyntaxKind::Arrow
                | SyntaxKind::Question
        ) {
            if in_generics
                && matches!(
                    kind,
                    SyntaxKind::Lt | SyntaxKind::Gt | SyntaxKind::Shr | SyntaxKind::Ushr
                )
            {
                return matches!(
                    prev,
                    SyntaxKind::KwExtends | SyntaxKind::KwSuper | SyntaxKind::Comma
                );
            }
            if matches!(
                kind,
                SyntaxKind::Plus | SyntaxKind::Minus | SyntaxKind::Bang | SyntaxKind::Tilde
            ) && !self.prev_was_value
            {
                // Prefix unary operator.
                return matches!(prev, SyntaxKind::KwReturn | SyntaxKind::KwThrow);
            }
            return true;
        }
        if matches!(kind, SyntaxKind::PlusPlus | SyntaxKind::MinusMinus) {
            return false;
        }
        if matches!(prev, SyntaxKind::PlusPlus | SyntaxKind::MinusMinus) {
            return matches!(kind, SyntaxKind::Ident);
        }
        if prev == SyntaxKind::RBrace {
            return matches!(
                kind,
                SyntaxKind::KwElse
                    | SyntaxKind::KwCatch
                    | SyntaxKind::KwFinally
                    | SyntaxKind::KwWhile
            );
        }
        if prev == SyntaxKind::RBracket && is_word(kind) {
            return true;
        }
        if is_word(prev) && is_word(kind) {
            return true;
        }
        if prev == SyntaxKind::Question && next_kind.is_some() && in_generics {
            return false;
        }
        // Annotation values and other punctuation adjacency.
        matches!(
            prev,
            SyntaxKind::StringLiteral
                | SyntaxKind::CharLiteral
                | SyntaxKind::IntLiteral
                | SyntaxKind::LongLiteral
                | SyntaxKind::FloatLiteral
                | SyntaxKind::DoubleLiteral
                | SyntaxKind::RParen
                | SyntaxKind::RBracket
        ) && is_word(kind)
            || prev == SyntaxKind::KwReturn && kind != SyntaxKind::Semi
            || prev == SyntaxKind::KwNew
            || prev == SyntaxKind::KwElse
    }

    fn format_token(
        &mut self,
        token: &SyntaxToken,
        next: Option<&SyntaxToken>,
        tokens: &[&SyntaxToken],
        index: usize,
        generic_ranges: &[TextRange],
    ) {
        let kind = token.kind();
        let text = token.text();
        let in_generics = self.in_generics(token, generic_ranges);
        let next_kind = next.map(SyntaxToken::kind);
        match kind {
            SyntaxKind::LineComment => {
                if !self.line_start {
                    self.space();
                }
                self.write(text);
                self.ensure_newline();
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::BlockComment => {
                if !self.line_start
                    && !matches!(
                        self.prev_kind,
                        None | Some(SyntaxKind::LParen | SyntaxKind::LBracket | SyntaxKind::LBrace)
                    )
                {
                    self.space();
                }
                self.write(text);
                if text.contains('\n') {
                    self.line_start = true;
                } else {
                    self.space();
                }
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::LBrace => {
                if !self.line_start && self.prev_kind != Some(SyntaxKind::LBrace) {
                    self.space();
                }
                self.write("{");
                if next_kind == Some(SyntaxKind::RBrace) {
                    self.indent += 1;
                } else {
                    self.indent += 1;
                    self.ensure_newline();
                }
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::RBrace => {
                if !self.line_start {
                    self.ensure_newline();
                }
                self.indent = self.indent.saturating_sub(1);
                self.write("}");
                let next = next_kind;
                if !matches!(
                    next,
                    Some(
                        SyntaxKind::Semi
                            | SyntaxKind::Comma
                            | SyntaxKind::RParen
                            | SyntaxKind::RBracket
                            | SyntaxKind::Dot
                            | SyntaxKind::KwElse
                            | SyntaxKind::KwCatch
                            | SyntaxKind::KwFinally
                            | SyntaxKind::KwWhile
                            | SyntaxKind::Colon
                    )
                ) && next.is_some()
                {
                    self.ensure_newline();
                }
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::Semi => {
                self.write(";");
                if self.paren_depth > 0 {
                    self.space();
                } else {
                    self.ensure_newline();
                }
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::Comma => {
                self.write(",");
                self.space();
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::LParen => {
                if self.needs_space_before(kind, self.prev_kind, next_kind, in_generics) {
                    self.space();
                }
                self.write("(");
                self.paren_depth += 1;
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::RParen => {
                self.write(")");
                self.paren_depth = self.paren_depth.saturating_sub(1);
                self.prev_kind = Some(kind);
                self.prev_was_value = true;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::LBracket => {
                self.write("[");
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::RBracket => {
                self.write("]");
                self.prev_kind = Some(kind);
                self.prev_was_value = true;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::Dot | SyntaxKind::ColonColon => {
                self.write(text);
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            SyntaxKind::At => {
                if !self.line_start
                    && matches!(
                        self.prev_kind,
                        Some(
                            SyntaxKind::KwPublic
                                | SyntaxKind::KwProtected
                                | SyntaxKind::KwPrivate
                                | SyntaxKind::KwStatic
                                | SyntaxKind::KwFinal
                                | SyntaxKind::KwAbstract
                        )
                    )
                {
                    self.space();
                }
                self.write("@");
                self.prev_kind = Some(kind);
                self.prev_was_value = false;
                self.prev_was_unary = false;
                return;
            }
            _ => {}
        }

        let is_unary = matches!(
            kind,
            SyntaxKind::Plus
                | SyntaxKind::Minus
                | SyntaxKind::PlusPlus
                | SyntaxKind::MinusMinus
                | SyntaxKind::Bang
                | SyntaxKind::Tilde
        ) && !self.prev_was_value;
        if self.needs_space_before(kind, self.prev_kind, next_kind, in_generics) {
            self.space();
        }
        self.write(text);
        let is_binary_op = matches!(
            kind,
            SyntaxKind::Plus
                | SyntaxKind::Minus
                | SyntaxKind::Star
                | SyntaxKind::Slash
                | SyntaxKind::Percent
                | SyntaxKind::Amp
                | SyntaxKind::Pipe
                | SyntaxKind::Caret
                | SyntaxKind::Eq
                | SyntaxKind::EqEq
                | SyntaxKind::BangEq
                | SyntaxKind::Lt
                | SyntaxKind::Gt
                | SyntaxKind::LtEq
                | SyntaxKind::GtEq
                | SyntaxKind::AmpAmp
                | SyntaxKind::PipePipe
                | SyntaxKind::Shl
                | SyntaxKind::Shr
                | SyntaxKind::Ushr
                | SyntaxKind::PlusEq
                | SyntaxKind::MinusEq
                | SyntaxKind::StarEq
                | SyntaxKind::SlashEq
                | SyntaxKind::PercentEq
                | SyntaxKind::AmpEq
                | SyntaxKind::PipeEq
                | SyntaxKind::CaretEq
                | SyntaxKind::ShlEq
                | SyntaxKind::ShrEq
                | SyntaxKind::UshrEq
                | SyntaxKind::Arrow
                | SyntaxKind::Question
        );
        let generic_angle = in_generics
            && matches!(
                kind,
                SyntaxKind::Lt | SyntaxKind::Gt | SyntaxKind::Shr | SyntaxKind::Ushr
            );
        if is_binary_op && !is_unary && !generic_angle {
            // Space after operator unless the next token closes a group.
            if !matches!(
                next_kind,
                None | Some(
                    SyntaxKind::Semi
                        | SyntaxKind::Comma
                        | SyntaxKind::RParen
                        | SyntaxKind::RBracket
                )
            ) {
                self.space();
            }
        } else if kind == SyntaxKind::Question
            && in_generics
            && !matches!(
                next_kind,
                Some(SyntaxKind::Gt | SyntaxKind::Comma | SyntaxKind::RParen)
            )
        {
            self.space();
        }
        self.prev_kind = Some(kind);
        self.prev_was_value = !is_unary
            && !matches!(
                kind,
                SyntaxKind::Dot | SyntaxKind::ColonColon | SyntaxKind::At | SyntaxKind::Arrow
            )
            && (kind.is_literal()
                || kind == SyntaxKind::Ident
                || kind.is_keyword()
                    && !matches!(
                        kind,
                        SyntaxKind::KwReturn
                            | SyntaxKind::KwThrow
                            | SyntaxKind::KwNew
                            | SyntaxKind::KwElse
                            | SyntaxKind::KwIf
                            | SyntaxKind::KwWhile
                            | SyntaxKind::KwFor
                            | SyntaxKind::KwSwitch
                            | SyntaxKind::KwCase
                            | SyntaxKind::KwDefault
                            | SyntaxKind::KwPackage
                            | SyntaxKind::KwImport
                            | SyntaxKind::KwClass
                            | SyntaxKind::KwInterface
                            | SyntaxKind::KwEnum
                            | SyntaxKind::KwRecord
                            | SyntaxKind::KwExtends
                            | SyntaxKind::KwImplements
                            | SyntaxKind::KwThrows
                            | SyntaxKind::KwPublic
                            | SyntaxKind::KwProtected
                            | SyntaxKind::KwPrivate
                            | SyntaxKind::KwStatic
                            | SyntaxKind::KwFinal
                            | SyntaxKind::KwAbstract
                            | SyntaxKind::KwVoid
                            | SyntaxKind::KwInt
                            | SyntaxKind::KwLong
                            | SyntaxKind::KwShort
                            | SyntaxKind::KwByte
                            | SyntaxKind::KwChar
                            | SyntaxKind::KwFloat
                            | SyntaxKind::KwDouble
                            | SyntaxKind::KwBoolean
                    )
                || matches!(
                    kind,
                    SyntaxKind::RParen | SyntaxKind::RBracket | SyntaxKind::RBrace
                ));
        self.prev_was_unary = is_unary;
        let _ = tokens;
        let _ = index;
    }

    fn finish(mut self) -> String {
        while self.out.ends_with(' ') || self.out.ends_with('\n') {
            self.out.pop();
        }
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        self.out
    }
}

fn is_word(kind: SyntaxKind) -> bool {
    kind == SyntaxKind::Ident || kind.is_keyword() || kind.is_literal()
}
