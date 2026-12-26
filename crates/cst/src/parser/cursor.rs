//! Token cursor and tree-building helpers.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Frame, Parser, SyntaxError};
use crate::lexer::LexToken;
use crate::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TextRange};

impl<'a> Parser<'a> {
    pub(super) fn skip_trivia_from(&self, mut idx: usize) -> usize {
        while idx < self.tokens.len() && self.tokens[idx].kind.is_trivia() {
            idx += 1;
        }
        idx
    }

    pub(super) fn sig_index(&self, n: usize) -> Option<usize> {
        let mut idx = self.skip_trivia_from(self.pos);
        if idx >= self.tokens.len() {
            return None;
        }
        for _ in 0..n {
            idx = self.skip_trivia_from(idx + 1);
            if idx >= self.tokens.len() {
                return None;
            }
        }
        Some(idx)
    }

    pub(super) fn peek_kind(&self) -> Option<SyntaxKind> {
        self.sig_index(0).map(|idx| self.tokens[idx].kind)
    }

    pub(super) fn nth_sig_kind(&self, n: usize) -> Option<SyntaxKind> {
        self.sig_index(n).map(|idx| self.tokens[idx].kind)
    }

    pub(super) fn at(&self, kind: SyntaxKind) -> bool {
        self.peek_kind() == Some(kind)
    }

    pub(super) fn at_eof(&self) -> bool {
        self.peek_kind().is_none()
    }

    pub(super) fn current_offset(&self) -> usize {
        self.sig_index(0)
            .map_or(self.src.len(), |idx| self.tokens[idx].start)
    }

    pub(super) fn current_range(&self) -> TextRange {
        if let Some(idx) = self.sig_index(0) {
            TextRange::new(self.tokens[idx].start, self.tokens[idx].end)
        } else {
            TextRange::new(self.src.len(), self.src.len())
        }
    }

    pub(super) fn kind_at_raw(&self, idx: usize) -> Option<SyntaxKind> {
        let idx = self.skip_trivia_from(idx);
        (idx < self.tokens.len()).then(|| self.tokens[idx].kind)
    }

    pub(super) fn sig_after(&self, idx: usize) -> usize {
        self.skip_trivia_from(idx + 1)
    }

    pub(super) fn kind_after(&self, idx: usize) -> Option<SyntaxKind> {
        let after = self.sig_after(idx);
        (after < self.tokens.len()).then(|| self.tokens[after].kind)
    }

    pub(super) fn drain_trivia(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        while self.pos < self.tokens.len() && self.tokens[self.pos].kind.is_trivia() {
            let token = self.tokens[self.pos];
            self.pos += 1;
            let text = self.src[token.start..token.end].into();
            let node = SyntaxToken::new(token.kind, text, TextRange::new(token.start, token.end));
            if let Some(frame) = self.frames.last_mut() {
                frame.children.push(SyntaxElement::Token(node));
            }
        }
    }

    pub(super) fn bump(&mut self) -> Option<SyntaxKind> {
        self.drain_trivia();
        if self.pos >= self.tokens.len() {
            return None;
        }
        let token = self.tokens[self.pos];
        self.pos += 1;
        let text = self.src[token.start..token.end].into();
        let syntax_token =
            SyntaxToken::new(token.kind, text, TextRange::new(token.start, token.end));
        if let Some(frame) = self.frames.last_mut() {
            frame.children.push(SyntaxElement::Token(syntax_token));
        }
        Some(token.kind)
    }

    pub(super) fn start_node(&mut self, kind: SyntaxKind) {
        self.drain_trivia();
        let start = self.current_offset();
        self.frames.push(Frame {
            kind,
            start,
            children: Vec::new(),
        });
    }

    pub(super) fn start_node_with_children(
        &mut self,
        kind: SyntaxKind,
        children: Vec<SyntaxElement>,
    ) {
        let start = children
            .first()
            .map_or_else(|| self.current_offset(), |child| child.range().start());
        self.frames.push(Frame {
            kind,
            start,
            children,
        });
    }

    pub(super) fn finish_node(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        let end = frame
            .children
            .last()
            .map_or(frame.start, |child| child.range().end());
        let node = SyntaxNode::new(frame.kind, frame.children, TextRange::new(frame.start, end));
        if let Some(parent) = self.frames.last_mut() {
            parent.children.push(SyntaxElement::Node(node));
        } else {
            self.root = Some(node);
        }
    }

    pub(super) fn node(&mut self, kind: SyntaxKind, parse: impl FnOnce(&mut Self)) {
        self.start_node(kind);
        parse(self);
        self.finish_node();
    }

    pub(super) fn children_len(&self) -> usize {
        self.frames.last().map_or(0, |frame| frame.children.len())
    }

    pub(super) fn take_children_from(&mut self, index: usize) -> Vec<SyntaxElement> {
        self.frames
            .last_mut()
            .map_or_else(Vec::new, |frame| frame.children.split_off(index))
    }

    pub(super) fn make_node(&self, kind: SyntaxKind, children: Vec<SyntaxElement>) -> SyntaxNode {
        let start = children
            .first()
            .map_or_else(|| self.current_offset(), |child| child.range().start());
        let end = children.last().map_or(start, |child| child.range().end());
        SyntaxNode::new(kind, children, TextRange::new(start, end))
    }

    pub(super) fn error(&mut self, message: impl Into<String>) {
        let range = self.current_range();
        self.errors.push(SyntaxError::new(message, range));
    }

    pub(super) fn error_bump(&mut self, message: impl Into<String>) {
        self.start_node(SyntaxKind::Error);
        self.error(message);
        if self.peek_kind().is_some() {
            self.bump();
        }
        self.finish_node();
    }

    pub(super) fn expect(&mut self, kind: SyntaxKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            self.error(format!("expected {:?}", kind));
            false
        }
    }

    pub(super) fn expect_ident(&mut self) -> bool {
        if self.at(SyntaxKind::Ident) {
            self.bump();
            true
        } else {
            self.error("expected identifier");
            false
        }
    }

    pub(super) fn expect_gt(&mut self) -> bool {
        self.drain_trivia();
        if self.pos >= self.tokens.len() {
            self.error("expected `>`");
            return false;
        }
        let token = self.tokens[self.pos];
        match token.kind {
            SyntaxKind::Gt => {
                self.bump();
                true
            }
            SyntaxKind::Shr | SyntaxKind::ShrEq | SyntaxKind::Ushr | SyntaxKind::UshrEq => {
                let text = &self.src[token.start..token.end];
                let first_end = token.start + 1;
                let rest = &text[1..];
                let rest_kind = match rest {
                    ">" => SyntaxKind::Gt,
                    ">=" => SyntaxKind::GtEq,
                    ">>" => SyntaxKind::Shr,
                    ">>=" => SyntaxKind::ShrEq,
                    _ => SyntaxKind::Invalid,
                };
                self.tokens[self.pos] = LexToken {
                    kind: SyntaxKind::Gt,
                    start: token.start,
                    end: first_end,
                };
                self.tokens.insert(
                    self.pos + 1,
                    LexToken {
                        kind: rest_kind,
                        start: first_end,
                        end: token.end,
                    },
                );
                self.bump();
                true
            }
            _ => {
                self.error("expected `>`");
                false
            }
        }
    }
}
