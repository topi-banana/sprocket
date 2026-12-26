//! Type reference and type argument parsing.

use alloc::vec;

use super::Parser;
use crate::{SyntaxElement, SyntaxKind};

impl<'a> Parser<'a> {
    pub(super) fn parse_type_ref(&mut self) {
        self.start_node(SyntaxKind::TypeRef);
        self.parse_type_ref_inner(true);
        self.finish_node();
    }

    pub(super) fn parse_base_type_ref(&mut self) {
        self.start_node(SyntaxKind::TypeRef);
        self.parse_type_ref_inner(false);
        self.finish_node();
    }

    pub(super) fn parse_type_ref_inner(&mut self, allow_arrays: bool) {
        while self.at(SyntaxKind::At) {
            if self.nth_sig_kind(1) == Some(SyntaxKind::KwInterface) {
                break;
            }
            self.parse_annotation();
        }
        match self.peek_kind() {
            Some(
                SyntaxKind::KwByte
                | SyntaxKind::KwShort
                | SyntaxKind::KwInt
                | SyntaxKind::KwLong
                | SyntaxKind::KwChar
                | SyntaxKind::KwFloat
                | SyntaxKind::KwDouble
                | SyntaxKind::KwBoolean,
            ) => self.node(SyntaxKind::PrimitiveType, |p| {
                p.bump();
            }),
            Some(SyntaxKind::KwVoid) => self.node(SyntaxKind::VoidType, |p| {
                p.bump();
            }),
            Some(SyntaxKind::Ident) => self.node(SyntaxKind::NamedType, |p| {
                p.parse_qualified_name();
                if p.at(SyntaxKind::Lt) {
                    p.parse_type_args();
                }
            }),
            _ => self.error_bump("expected type"),
        }
        if allow_arrays {
            loop {
                while self.at(SyntaxKind::At)
                    && self.nth_sig_kind(1) != Some(SyntaxKind::KwInterface)
                {
                    self.parse_annotation();
                }
                if self.at(SyntaxKind::LBracket)
                    && self.nth_sig_kind(1) == Some(SyntaxKind::RBracket)
                {
                    let children = self.take_children_from(0);
                    let element = self.make_node(SyntaxKind::TypeRef, children);
                    self.start_node_with_children(
                        SyntaxKind::ArrayType,
                        vec![SyntaxElement::Node(element)],
                    );
                    self.bump();
                    self.bump();
                    self.finish_node();
                } else {
                    break;
                }
            }
        }
    }

    pub(super) fn parse_type_args(&mut self) {
        self.node(SyntaxKind::TypeArgs, |p| {
            if !p.expect(SyntaxKind::Lt) {
                return;
            }
            if !p.at(SyntaxKind::Gt) {
                p.node(SyntaxKind::TypeArgList, |p| {
                    loop {
                        p.node(SyntaxKind::TypeArg, |p| {
                            if p.at(SyntaxKind::Question) {
                                p.node(SyntaxKind::WildcardType, |p| {
                                    p.bump();
                                    if p.at(SyntaxKind::KwExtends) || p.at(SyntaxKind::KwSuper) {
                                        p.bump();
                                    }
                                    if p.at(SyntaxKind::Ident)
                                        || p.peek_kind().is_some_and(|kind| {
                                            matches!(
                                                kind,
                                                SyntaxKind::KwByte
                                                    | SyntaxKind::KwShort
                                                    | SyntaxKind::KwInt
                                                    | SyntaxKind::KwLong
                                                    | SyntaxKind::KwChar
                                                    | SyntaxKind::KwFloat
                                                    | SyntaxKind::KwDouble
                                                    | SyntaxKind::KwBoolean
                                            )
                                        })
                                    {
                                        p.parse_type_ref();
                                    }
                                });
                            } else {
                                p.parse_type_ref();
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
            p.expect_gt();
        });
    }
}
