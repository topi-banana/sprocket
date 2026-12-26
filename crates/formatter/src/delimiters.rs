use sprocket_cst::SyntaxKind;

use crate::output::Formatter;

impl Formatter<'_> {
    pub(super) fn format_lbrace(&mut self, next_kind: Option<SyntaxKind>) {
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
        self.prev_kind = Some(SyntaxKind::LBrace);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_rbrace(&mut self, next_kind: Option<SyntaxKind>) {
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
        self.prev_kind = Some(SyntaxKind::RBrace);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_semi(&mut self) {
        self.write(";");
        if self.paren_depth > 0 {
            self.space();
        } else {
            self.ensure_newline();
        }
        self.prev_kind = Some(SyntaxKind::Semi);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_comma(&mut self) {
        self.write(",");
        self.space();
        self.prev_kind = Some(SyntaxKind::Comma);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_lparen(&mut self, next_kind: Option<SyntaxKind>, in_generics: bool) {
        if self.needs_space_before(SyntaxKind::LParen, self.prev_kind, next_kind, in_generics) {
            self.space();
        }
        self.write("(");
        self.paren_depth += 1;
        self.prev_kind = Some(SyntaxKind::LParen);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_rparen(&mut self) {
        self.write(")");
        self.paren_depth = self.paren_depth.saturating_sub(1);
        self.prev_kind = Some(SyntaxKind::RParen);
        self.prev_was_value = true;
        self.prev_was_unary = false;
    }

    pub(super) fn format_lbracket(&mut self) {
        self.write("[");
        self.prev_kind = Some(SyntaxKind::LBracket);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_rbracket(&mut self) {
        self.write("]");
        self.prev_kind = Some(SyntaxKind::RBracket);
        self.prev_was_value = true;
        self.prev_was_unary = false;
    }

    pub(super) fn format_dot(&mut self, kind: SyntaxKind, text: &str) {
        self.write(text);
        self.prev_kind = Some(kind);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_at(&mut self) {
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
        self.prev_kind = Some(SyntaxKind::At);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }
}
