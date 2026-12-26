//! Token-level scanning helpers used for lookahead.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn is_modifier_keyword(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::KwPublic
                | SyntaxKind::KwProtected
                | SyntaxKind::KwPrivate
                | SyntaxKind::KwStatic
                | SyntaxKind::KwFinal
                | SyntaxKind::KwAbstract
                | SyntaxKind::KwNative
                | SyntaxKind::KwSynchronized
                | SyntaxKind::KwTransient
                | SyntaxKind::KwVolatile
                | SyntaxKind::KwStrictfp
                | SyntaxKind::KwDefault
                | SyntaxKind::KwSealed
        )
    }

    pub(super) fn skip_annotation_from(&self, at: usize) -> usize {
        let mut idx = self.sig_after(at);
        if self.kind_at_raw(idx) == Some(SyntaxKind::Ident) {
            idx = self.scan_qualified_end(idx);
        }
        if self.kind_at_raw(idx) == Some(SyntaxKind::LParen) {
            idx = self.skip_balanced_from(idx, SyntaxKind::LParen, SyntaxKind::RParen);
        }
        idx
    }

    pub(super) fn skip_modifiers_from(&self, mut idx: usize) -> usize {
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 1000 {
                return idx;
            }
            let Some(kind) = self.kind_at_raw(idx) else {
                return idx;
            };
            if Self::is_modifier_keyword(kind) {
                idx = self.sig_after(idx);
            } else if kind == SyntaxKind::Ident
                && &self.src[self.tokens[idx].start..self.tokens[idx].end] == "non"
                && self.kind_at_raw(self.sig_after(idx)) == Some(SyntaxKind::Minus)
                && self.kind_at_raw(self.sig_after(self.sig_after(idx)))
                    == Some(SyntaxKind::KwSealed)
            {
                idx = self.sig_after(self.sig_after(self.sig_after(idx)));
            } else if kind == SyntaxKind::At {
                let next = self.kind_after(idx);
                if next == Some(SyntaxKind::KwInterface) {
                    return self.skip_trivia_from(idx);
                }
                idx = self.skip_annotation_from(idx);
            } else {
                return self.skip_trivia_from(idx);
            }
        }
    }

    pub(super) fn skip_balanced_from(
        &self,
        open_idx: usize,
        open: SyntaxKind,
        close: SyntaxKind,
    ) -> usize {
        let mut depth = 0usize;
        let mut idx = open_idx;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 100_000 || idx >= self.tokens.len() {
                return self.tokens.len();
            }
            match self.kind_at_raw(idx) {
                Some(kind) if kind == open => depth += 1,
                Some(kind) if kind == close => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                None => return self.tokens.len(),
                _ => {}
            }
            idx = self.sig_after(idx);
        }
    }

    pub(super) fn scan_qualified_end(&self, idx: usize) -> usize {
        if self.kind_at_raw(idx) != Some(SyntaxKind::Ident) {
            return self.skip_trivia_from(idx);
        }
        let mut current = idx;
        loop {
            let dot = self.sig_after(current);
            if self.kind_at_raw(dot) == Some(SyntaxKind::Dot)
                && self.kind_after(dot) == Some(SyntaxKind::Ident)
            {
                current = self.sig_after(dot);
            } else {
                return self.sig_after(current);
            }
        }
    }

    pub(super) fn scan_angles_end(&self, open_idx: usize) -> usize {
        let mut depth = 0usize;
        let mut idx = open_idx;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 100_000 || idx >= self.tokens.len() {
                return self.tokens.len();
            }
            match self.kind_at_raw(idx) {
                Some(SyntaxKind::Lt) => depth += 1,
                Some(SyntaxKind::Gt) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::Shr) => {
                    depth = depth.saturating_sub(2);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::Ushr) => {
                    depth = depth.saturating_sub(3);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::ShrEq) | Some(SyntaxKind::UshrEq) => {
                    depth = depth.saturating_sub(2);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::Semi | SyntaxKind::LBrace | SyntaxKind::RParen) => {
                    return self.skip_trivia_from(idx);
                }
                None => return self.tokens.len(),
                _ => {}
            }
            idx = self.sig_after(idx);
        }
    }

    pub(super) fn scan_base_type_end(&self, idx: usize) -> Option<usize> {
        let idx = self.skip_trivia_from(idx);
        let kind = self.kind_at_raw(idx)?;
        let mut end = match kind {
            SyntaxKind::KwByte
            | SyntaxKind::KwShort
            | SyntaxKind::KwInt
            | SyntaxKind::KwLong
            | SyntaxKind::KwChar
            | SyntaxKind::KwFloat
            | SyntaxKind::KwDouble
            | SyntaxKind::KwBoolean
            | SyntaxKind::KwVoid => self.sig_after(idx),
            SyntaxKind::Ident => {
                let mut end = self.scan_qualified_end(idx);
                if self.kind_at_raw(end) == Some(SyntaxKind::Lt) {
                    end = self.scan_angles_end(end);
                }
                end
            }
            _ => return None,
        };
        end = self.skip_trivia_from(end);
        Some(end)
    }

    pub(super) fn scan_type_end(&self, idx: usize) -> Option<usize> {
        let mut end = self.scan_base_type_end(idx)?;
        loop {
            if self.kind_at_raw(end) == Some(SyntaxKind::LBracket)
                && self.kind_after(end) == Some(SyntaxKind::RBracket)
            {
                end = self.sig_after(self.sig_after(end));
            } else {
                return Some(self.skip_trivia_from(end));
            }
        }
    }
}
