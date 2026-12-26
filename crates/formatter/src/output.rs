use alloc::string::String;

use sprocket_cst::{SyntaxKind, SyntaxToken, TextRange};

use crate::config::FormatterConfig;

pub(super) struct Formatter<'a> {
    pub(super) config: &'a FormatterConfig,
    pub(super) out: String,
    pub(super) line_start: bool,
    pub(super) indent: usize,
    pub(super) paren_depth: usize,
    pub(super) prev_kind: Option<SyntaxKind>,
    pub(super) prev_was_value: bool,
    pub(super) prev_was_unary: bool,
}

impl<'a> Formatter<'a> {
    pub(super) fn new(config: &'a FormatterConfig) -> Self {
        Self {
            config,
            out: String::new(),
            line_start: true,
            indent: 0,
            paren_depth: 0,
            prev_kind: None,
            prev_was_value: false,
            prev_was_unary: false,
        }
    }

    pub(super) fn in_generics(&self, token: &SyntaxToken, ranges: &[TextRange]) -> bool {
        ranges
            .iter()
            .any(|range| range.contains(token.range().start()))
    }

    pub(super) fn ensure_newline(&mut self) {
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.line_start = true;
    }

    pub(super) fn write_indent(&mut self) {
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

    pub(super) fn space(&mut self) {
        if !self.line_start && !self.out.ends_with(' ') && !self.out.ends_with('\n') {
            self.out.push(' ');
        }
    }

    pub(super) fn write(&mut self, text: &str) {
        self.write_indent();
        self.out.push_str(text);
    }

    pub(super) fn finish(mut self) -> String {
        while self.out.ends_with(' ') || self.out.ends_with('\n') {
            self.out.pop();
        }
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        self.out
    }
}
