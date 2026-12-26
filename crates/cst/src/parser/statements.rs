//! Statements: blocks, local declarations, conditionals, and loops.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_block(&mut self) {
        self.node(SyntaxKind::Block, |p| {
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                p.parse_statement();
                if p.pos == before {
                    p.error_bump("unexpected token in block");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    pub(super) fn parse_statement(&mut self) {
        self.start_node(SyntaxKind::Statement);
        match self.peek_kind() {
            Some(SyntaxKind::LBrace) => self.parse_block(),
            Some(SyntaxKind::Semi) => self.node(SyntaxKind::EmptyStmt, |p| {
                p.bump();
            }),
            Some(SyntaxKind::KwIf) => self.parse_if_stmt(),
            Some(SyntaxKind::KwWhile) => self.parse_while_stmt(),
            Some(SyntaxKind::KwDo) => self.parse_do_while_stmt(),
            Some(SyntaxKind::KwFor) => {
                if self.for_is_enhanced() {
                    self.parse_enhanced_for_stmt();
                } else {
                    self.parse_for_stmt();
                }
            }
            Some(SyntaxKind::KwReturn) => self.parse_return_stmt(),
            Some(SyntaxKind::KwBreak) => self.parse_break_stmt(),
            Some(SyntaxKind::KwContinue) => self.parse_continue_stmt(),
            Some(SyntaxKind::KwThrow) => self.parse_throw_stmt(),
            Some(SyntaxKind::KwTry) => self.parse_try_stmt(),
            Some(SyntaxKind::KwSwitch) => self.parse_switch_stmt(),
            Some(SyntaxKind::KwSynchronized) => self.parse_synchronized_stmt(),
            Some(SyntaxKind::KwAssert) => self.parse_assert_stmt(),
            Some(SyntaxKind::KwYield) => self.parse_yield_stmt(),
            _ if self.type_decl_kind_ahead().is_some() => self.parse_type_decl(),
            Some(SyntaxKind::Ident) if self.nth_sig_kind(1) == Some(SyntaxKind::Colon) => {
                self.node(SyntaxKind::LabeledStmt, |p| {
                    p.bump();
                    p.bump();
                    p.parse_statement();
                });
            }
            _ if self.looks_like_local_var_decl() => self.parse_local_var_decl_stmt(),
            Some(_) => {
                self.node(SyntaxKind::ExprStmt, |p| {
                    p.parse_expr();
                    p.expect(SyntaxKind::Semi);
                });
            }
            None => self.error_bump("expected statement"),
        }
        self.finish_node();
    }

    pub(super) fn parse_local_var_decl_stmt(&mut self) {
        self.node(SyntaxKind::LocalVarDeclStmt, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            p.parse_var_decl_list();
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_local_var_decl_no_semi(&mut self) {
        self.node(SyntaxKind::LocalVarDeclNoSemi, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            p.parse_var_decl_list();
        });
    }

    pub(super) fn parse_expr_list_node(&mut self) {
        self.node(SyntaxKind::ExprList, |p| {
            loop {
                p.parse_expr();
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
        });
    }

    pub(super) fn parse_if_stmt(&mut self) {
        self.node(SyntaxKind::IfStmt, |p| {
            p.expect(SyntaxKind::KwIf);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
            if p.at(SyntaxKind::KwElse) {
                p.node(SyntaxKind::ElseClause, |p| {
                    p.bump();
                    p.parse_statement();
                });
            }
        });
    }

    pub(super) fn parse_while_stmt(&mut self) {
        self.node(SyntaxKind::WhileStmt, |p| {
            p.expect(SyntaxKind::KwWhile);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
        });
    }

    pub(super) fn parse_do_while_stmt(&mut self) {
        self.node(SyntaxKind::DoWhileStmt, |p| {
            p.expect(SyntaxKind::KwDo);
            p.parse_statement();
            p.expect(SyntaxKind::KwWhile);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_for_stmt(&mut self) {
        self.node(SyntaxKind::ForStmt, |p| {
            p.expect(SyntaxKind::KwFor);
            p.expect(SyntaxKind::LParen);
            if !p.at(SyntaxKind::Semi) {
                p.node(SyntaxKind::ForInit, |p| {
                    if p.looks_like_local_var_decl() {
                        p.parse_local_var_decl_no_semi();
                    } else {
                        p.parse_expr_list_node();
                    }
                });
            }
            p.expect(SyntaxKind::Semi);
            if !p.at(SyntaxKind::Semi) {
                p.parse_expr();
            }
            p.expect(SyntaxKind::Semi);
            if !p.at(SyntaxKind::RParen) {
                p.parse_expr_list_node();
            }
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
        });
    }

    pub(super) fn parse_enhanced_for_stmt(&mut self) {
        self.node(SyntaxKind::EnhancedForStmt, |p| {
            p.expect(SyntaxKind::KwFor);
            p.expect(SyntaxKind::LParen);
            p.parse_modifiers();
            p.parse_type_ref();
            p.expect_ident();
            p.expect(SyntaxKind::Colon);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
        });
    }
}
