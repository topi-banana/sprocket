//! Primary expressions: literals, arguments, arrays, lambdas, and switches.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_primary_concrete(&mut self) {
        let Some(kind) = self.peek_kind() else {
            self.error_bump("expected expression");
            return;
        };
        if self.looks_like_class_literal() {
            self.node(SyntaxKind::ClassLiteralExpr, |p| {
                p.parse_type_ref();
                p.expect(SyntaxKind::Dot);
                p.expect(SyntaxKind::KwClass);
            });
            return;
        }
        match kind {
            kind if kind.is_literal() => {
                self.node(SyntaxKind::LiteralExpr, |p| p.parse_literal());
            }
            SyntaxKind::Ident => {
                if self.nth_sig_kind(1) == Some(SyntaxKind::Arrow) {
                    self.parse_lambda();
                } else {
                    self.node(SyntaxKind::NameExpr, |p| {
                        p.bump();
                    });
                }
            }
            SyntaxKind::LParen => {
                if self.looks_like_lambda() {
                    self.parse_lambda();
                } else {
                    self.node(SyntaxKind::ParenExpr, |p| {
                        p.bump();
                        p.parse_expr();
                        p.expect(SyntaxKind::RParen);
                    });
                }
            }
            SyntaxKind::KwThis => self.node(SyntaxKind::ThisExpr, |p| {
                p.bump();
            }),
            SyntaxKind::KwSuper => self.node(SyntaxKind::SuperExpr, |p| {
                p.bump();
            }),
            SyntaxKind::KwNew => self.parse_new_expr(),
            SyntaxKind::KwSwitch => self.parse_switch_expr(),
            SyntaxKind::LBrace => self.parse_array_init(),
            _ => self.error_bump("expected expression"),
        }
    }

    pub(super) fn parse_literal(&mut self) {
        self.node(SyntaxKind::Literal, |p| {
            if p.peek_kind().is_some_and(SyntaxKind::is_literal) {
                p.bump();
            } else {
                p.error("expected literal");
            }
        });
    }

    pub(super) fn parse_arg_list(&mut self) {
        self.node(SyntaxKind::ArgList, |p| {
            p.expect(SyntaxKind::LParen);
            if !p.at(SyntaxKind::RParen) {
                loop {
                    p.parse_expr();
                    if p.at(SyntaxKind::Comma) {
                        p.bump();
                    } else {
                        break;
                    }
                }
            }
            p.expect(SyntaxKind::RParen);
        });
    }

    pub(super) fn parse_new_expr(&mut self) {
        let new_idx = self.sig_index(0).unwrap_or(self.pos);
        let after_new = self.sig_after(new_idx);
        let is_array = self
            .scan_base_type_end(after_new)
            .is_some_and(|after_type| self.kind_at_raw(after_type) == Some(SyntaxKind::LBracket));
        if is_array {
            self.node(SyntaxKind::NewArrayExpr, |p| {
                p.expect(SyntaxKind::KwNew);
                p.parse_base_type_ref();
                while p.at(SyntaxKind::LBracket) {
                    p.node(SyntaxKind::ArrayDim, |p| {
                        p.bump();
                        if !p.at(SyntaxKind::RBracket) {
                            p.parse_expr();
                        }
                        p.expect(SyntaxKind::RBracket);
                    });
                }
                if p.at(SyntaxKind::LBrace) {
                    p.parse_array_init();
                }
            });
        } else {
            self.node(SyntaxKind::NewExpr, |p| {
                p.expect(SyntaxKind::KwNew);
                p.parse_base_type_ref();
                p.parse_arg_list();
                if p.at(SyntaxKind::LBrace) {
                    p.parse_class_body();
                }
            });
        }
    }

    pub(super) fn parse_array_init(&mut self) {
        self.node(SyntaxKind::ArrayInit, |p| {
            p.expect(SyntaxKind::LBrace);
            if !p.at(SyntaxKind::RBrace) {
                p.node(SyntaxKind::ArrayInitList, |p| {
                    loop {
                        p.node(SyntaxKind::ArrayInitElement, |p| {
                            if p.at(SyntaxKind::LBrace) {
                                p.parse_array_init();
                            } else if p.at(SyntaxKind::At) {
                                p.parse_annotation();
                            } else {
                                p.parse_expr();
                            }
                        });
                        if p.at(SyntaxKind::Comma) {
                            p.bump();
                            if p.at(SyntaxKind::RBrace) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                });
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    pub(super) fn parse_lambda(&mut self) {
        self.node(SyntaxKind::LambdaExpr, |p| {
            p.node(SyntaxKind::LambdaParams, |p| {
                if p.at(SyntaxKind::Ident) {
                    p.bump();
                } else {
                    p.expect(SyntaxKind::LParen);
                    if !p.at(SyntaxKind::RParen) {
                        loop {
                            if p.at(SyntaxKind::Ident)
                                && matches!(
                                    p.nth_sig_kind(1),
                                    Some(SyntaxKind::Comma | SyntaxKind::RParen)
                                )
                            {
                                p.bump();
                            } else {
                                p.parse_param();
                            }
                            if p.at(SyntaxKind::Comma) {
                                p.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    p.expect(SyntaxKind::RParen);
                }
            });
            p.expect(SyntaxKind::Arrow);
            p.node(SyntaxKind::LambdaBody, |p| {
                if p.at(SyntaxKind::LBrace) {
                    p.parse_block();
                } else {
                    p.parse_expr();
                }
            });
        });
    }

    pub(super) fn parse_switch_expr(&mut self) {
        self.node(SyntaxKind::SwitchExpr, |p| {
            p.expect(SyntaxKind::KwSwitch);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                p.node(SyntaxKind::SwitchExprCase, |p| {
                    p.parse_switch_label();
                    p.parse_expr();
                    if p.at(SyntaxKind::Semi) {
                        p.bump();
                    }
                });
                if p.pos == before {
                    p.error_bump("unexpected token in switch expression");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }
}
