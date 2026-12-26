//! Class member declarations and variable declarator lists.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_member(&mut self) {
        self.start_node(SyntaxKind::Member);
        match self.member_kind_ahead() {
            Some(SyntaxKind::FieldDecl) => self.parse_field_decl(),
            Some(SyntaxKind::MethodDecl) => self.parse_method_decl(),
            Some(SyntaxKind::ConstructorDecl) => self.parse_constructor_decl(),
            Some(SyntaxKind::InitializerBlock) => self.parse_initializer_block(),
            Some(SyntaxKind::TypeDecl) => self.parse_type_decl(),
            Some(SyntaxKind::EmptyDecl) => self.node(SyntaxKind::EmptyDecl, |p| {
                p.expect(SyntaxKind::Semi);
            }),
            _ => self.error_bump("expected class member"),
        }
        self.finish_node();
    }

    pub(super) fn parse_field_decl(&mut self) {
        self.node(SyntaxKind::FieldDecl, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            p.parse_var_decl_list();
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_method_decl(&mut self) {
        self.node(SyntaxKind::MethodDecl, |p| {
            p.parse_modifiers();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            p.parse_type_ref();
            p.expect_ident();
            p.parse_param_list();
            if p.at(SyntaxKind::KwThrows) {
                p.parse_throws_clause();
            }
            if p.at(SyntaxKind::KwDefault) {
                p.bump();
                if p.at(SyntaxKind::At) {
                    p.parse_annotation();
                } else {
                    p.parse_expr();
                }
            }
            if p.at(SyntaxKind::LBrace) {
                p.parse_block();
            } else {
                p.expect(SyntaxKind::Semi);
            }
        });
    }

    pub(super) fn parse_constructor_decl(&mut self) {
        self.node(SyntaxKind::ConstructorDecl, |p| {
            p.parse_modifiers();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            p.expect_ident();
            p.parse_param_list();
            if p.at(SyntaxKind::KwThrows) {
                p.parse_throws_clause();
            }
            p.parse_block();
        });
    }

    pub(super) fn parse_initializer_block(&mut self) {
        self.node(SyntaxKind::InitializerBlock, |p| {
            if p.at(SyntaxKind::KwStatic) {
                p.bump();
            }
            p.parse_block();
        });
    }

    pub(super) fn parse_var_decl_list(&mut self) {
        self.node(SyntaxKind::VarDeclList, |p| {
            loop {
                p.node(SyntaxKind::VarDeclarator, |p| {
                    p.expect_ident();
                    p.parse_trailing_array_dims();
                    if p.at(SyntaxKind::Eq) {
                        p.bump();
                        p.parse_expr();
                    }
                });
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
        });
    }

    pub(super) fn parse_trailing_array_dims(&mut self) {
        loop {
            while self.at(SyntaxKind::At) {
                let next = self.nth_sig_kind(1);
                if next == Some(SyntaxKind::KwInterface) {
                    return;
                }
                self.parse_annotation();
            }
            if self.at(SyntaxKind::LBracket) && self.nth_sig_kind(1) == Some(SyntaxKind::RBracket) {
                self.bump();
                self.bump();
            } else {
                break;
            }
        }
    }
}
