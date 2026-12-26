//! Jumps, exception handling, switches, and other flow statements.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_return_stmt(&mut self) {
        self.node(SyntaxKind::ReturnStmt, |p| {
            p.expect(SyntaxKind::KwReturn);
            if !p.at(SyntaxKind::Semi) {
                p.parse_expr();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_break_stmt(&mut self) {
        self.node(SyntaxKind::BreakStmt, |p| {
            p.expect(SyntaxKind::KwBreak);
            if p.at(SyntaxKind::Ident) {
                p.bump();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_continue_stmt(&mut self) {
        self.node(SyntaxKind::ContinueStmt, |p| {
            p.expect(SyntaxKind::KwContinue);
            if p.at(SyntaxKind::Ident) {
                p.bump();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_throw_stmt(&mut self) {
        self.node(SyntaxKind::ThrowStmt, |p| {
            p.expect(SyntaxKind::KwThrow);
            p.parse_expr();
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_try_stmt(&mut self) {
        self.node(SyntaxKind::TryStmt, |p| {
            p.expect(SyntaxKind::KwTry);
            if p.at(SyntaxKind::LParen) {
                p.node(SyntaxKind::ResourceList, |p| {
                    p.bump();
                    while !p.at(SyntaxKind::RParen) && !p.at_eof() {
                        let before = p.pos;
                        p.node(SyntaxKind::Resource, |p| {
                            if p.looks_like_local_var_decl() {
                                p.parse_local_var_decl_no_semi();
                            } else {
                                p.parse_expr();
                            }
                        });
                        if p.at(SyntaxKind::Semi) {
                            p.bump();
                        } else {
                            break;
                        }
                        if p.pos == before {
                            break;
                        }
                    }
                    p.expect(SyntaxKind::RParen);
                });
            }
            p.parse_block();
            while p.at(SyntaxKind::KwCatch) {
                p.node(SyntaxKind::CatchClause, |p| {
                    p.expect(SyntaxKind::KwCatch);
                    p.expect(SyntaxKind::LParen);
                    p.parse_modifiers();
                    p.parse_type_list();
                    while p.at(SyntaxKind::Pipe) {
                        p.bump();
                        p.parse_type_ref();
                    }
                    p.expect_ident();
                    p.expect(SyntaxKind::RParen);
                    p.parse_block();
                });
            }
            if p.at(SyntaxKind::KwFinally) {
                p.node(SyntaxKind::FinallyClause, |p| {
                    p.bump();
                    p.parse_block();
                });
            }
        });
    }

    pub(super) fn parse_switch_stmt(&mut self) {
        self.node(SyntaxKind::SwitchStmt, |p| {
            p.expect(SyntaxKind::KwSwitch);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                if p.at(SyntaxKind::KwCase) || p.at(SyntaxKind::KwDefault) {
                    p.parse_switch_case();
                } else {
                    p.error_bump("expected switch label");
                }
                if p.pos == before {
                    p.error_bump("unexpected token in switch");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    pub(super) fn parse_switch_case(&mut self) {
        self.node(SyntaxKind::SwitchCase, |p| {
            p.parse_switch_label();
            while !p.at(SyntaxKind::KwCase)
                && !p.at(SyntaxKind::KwDefault)
                && !p.at(SyntaxKind::RBrace)
                && !p.at_eof()
            {
                let before = p.pos;
                p.parse_statement();
                if p.pos == before {
                    p.error_bump("unexpected token in switch case");
                }
            }
        });
    }

    pub(super) fn parse_switch_label(&mut self) {
        self.node(SyntaxKind::SwitchLabel, |p| {
            if p.at(SyntaxKind::KwCase) {
                p.bump();
                p.parse_expr_list_node();
            } else if p.at(SyntaxKind::KwDefault) {
                p.bump();
            } else {
                p.error("expected switch label");
                return;
            }
            if p.at(SyntaxKind::Colon) || p.at(SyntaxKind::Semi) || p.at(SyntaxKind::Arrow) {
                p.bump();
            } else {
                p.error("expected `:`, `;`, or `->` after switch label");
            }
        });
    }

    pub(super) fn parse_synchronized_stmt(&mut self) {
        self.node(SyntaxKind::SynchronizedStmt, |p| {
            p.expect(SyntaxKind::KwSynchronized);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_block();
        });
    }

    pub(super) fn parse_assert_stmt(&mut self) {
        self.node(SyntaxKind::AssertStmt, |p| {
            p.expect(SyntaxKind::KwAssert);
            p.parse_expr();
            if p.at(SyntaxKind::Colon) {
                p.bump();
                p.parse_expr();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_yield_stmt(&mut self) {
        self.node(SyntaxKind::YieldStmt, |p| {
            p.expect(SyntaxKind::KwYield);
            p.parse_expr();
            p.expect(SyntaxKind::Semi);
        });
    }
}
