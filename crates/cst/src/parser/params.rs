//! Parameter, throws, type-list, and type-parameter parsing.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_param_list(&mut self) {
        self.node(SyntaxKind::ParamList, |p| {
            p.expect(SyntaxKind::LParen);
            if !p.at(SyntaxKind::RParen) {
                loop {
                    let before = p.pos;
                    p.parse_param();
                    if p.pos == before {
                        p.error_bump("expected parameter");
                    }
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

    pub(super) fn parse_param(&mut self) {
        self.node(SyntaxKind::Param, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            while p.at(SyntaxKind::At) {
                let next = p.nth_sig_kind(1);
                if next == Some(SyntaxKind::KwInterface) {
                    break;
                }
                p.parse_annotation();
            }
            if p.at(SyntaxKind::Ellipsis) {
                p.bump();
            }
            if p.at(SyntaxKind::KwThis) {
                p.bump();
                if p.at(SyntaxKind::Dot) {
                    p.bump();
                    p.expect_ident();
                }
            } else {
                p.expect_ident();
                p.parse_trailing_array_dims();
            }
        });
    }

    pub(super) fn parse_throws_clause(&mut self) {
        self.node(SyntaxKind::ThrowsClause, |p| {
            p.expect(SyntaxKind::KwThrows);
            p.parse_type_list();
        });
    }

    pub(super) fn parse_type_list(&mut self) {
        self.node(SyntaxKind::TypeList, |p| {
            loop {
                p.parse_type_ref();
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
        });
    }

    pub(super) fn parse_type_params(&mut self) {
        self.node(SyntaxKind::TypeParamList, |p| {
            if !p.expect(SyntaxKind::Lt) {
                return;
            }
            loop {
                p.node(SyntaxKind::TypeParam, |p| {
                    while p.at(SyntaxKind::At) {
                        let next = p.nth_sig_kind(1);
                        if next == Some(SyntaxKind::KwInterface) {
                            break;
                        }
                        p.parse_annotation();
                    }
                    p.expect_ident();
                    if p.at(SyntaxKind::KwExtends) {
                        p.bump();
                        p.parse_type_ref();
                        while p.at(SyntaxKind::Amp) {
                            p.bump();
                            p.parse_type_ref();
                        }
                    }
                });
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
            p.expect_gt();
        });
    }
}
