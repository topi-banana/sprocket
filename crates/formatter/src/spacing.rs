use sprocket_cst::SyntaxKind;

use crate::output::Formatter;

impl Formatter<'_> {
    pub(super) fn needs_space_before(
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
}

fn is_word(kind: SyntaxKind) -> bool {
    kind == SyntaxKind::Ident || kind.is_keyword() || kind.is_literal()
}
