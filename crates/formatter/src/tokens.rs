use sprocket_cst::{SyntaxKind, SyntaxToken, TextRange};

use crate::output::Formatter;

impl Formatter<'_> {
    pub(super) fn format_token(
        &mut self,
        token: &SyntaxToken,
        next: Option<&SyntaxToken>,
        generic_ranges: &[TextRange],
    ) {
        let kind = token.kind();
        let text = token.text();
        let in_generics = self.in_generics(token, generic_ranges);
        let next_kind = next.map(SyntaxToken::kind);
        match kind {
            SyntaxKind::LineComment => {
                self.format_line_comment(text);
                return;
            }
            SyntaxKind::BlockComment => {
                self.format_block_comment(text);
                return;
            }
            SyntaxKind::LBrace => {
                self.format_lbrace(next_kind);
                return;
            }
            SyntaxKind::RBrace => {
                self.format_rbrace(next_kind);
                return;
            }
            SyntaxKind::Semi => {
                self.format_semi();
                return;
            }
            SyntaxKind::Comma => {
                self.format_comma();
                return;
            }
            SyntaxKind::LParen => {
                self.format_lparen(next_kind, in_generics);
                return;
            }
            SyntaxKind::RParen => {
                self.format_rparen();
                return;
            }
            SyntaxKind::LBracket => {
                self.format_lbracket();
                return;
            }
            SyntaxKind::RBracket => {
                self.format_rbracket();
                return;
            }
            SyntaxKind::Dot | SyntaxKind::ColonColon => {
                self.format_dot(kind, text);
                return;
            }
            SyntaxKind::At => {
                self.format_at();
                return;
            }
            _ => {}
        }
        self.format_other_token(kind, text, next_kind, in_generics);
    }

    fn format_other_token(
        &mut self,
        kind: SyntaxKind,
        text: &str,
        next_kind: Option<SyntaxKind>,
        in_generics: bool,
    ) {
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
    }
}
