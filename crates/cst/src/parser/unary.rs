//! Unary, cast, and postfix expression parsing.

use alloc::vec;

use super::Parser;
use crate::{SyntaxElement, SyntaxKind};

impl<'a> Parser<'a> {
    pub(super) fn parse_unary_concrete(&mut self) {
        if let Some(kind) = self.peek_kind()
            && Self::is_unary_op(kind)
        {
            self.start_node(SyntaxKind::UnaryExpr);
            self.parse_unary_op();
            self.start_node(SyntaxKind::Expr);
            self.parse_unary_concrete();
            self.finish_node();
            self.finish_node();
            return;
        }
        if self.at(SyntaxKind::LParen) && self.looks_like_cast() {
            self.start_node(SyntaxKind::CastExpr);
            self.bump();
            self.parse_type_ref();
            while self.at(SyntaxKind::Amp) {
                self.bump();
                self.parse_type_ref();
            }
            self.expect(SyntaxKind::RParen);
            self.start_node(SyntaxKind::Expr);
            self.parse_unary_concrete();
            self.finish_node();
            self.finish_node();
            return;
        }
        self.parse_postfix_concrete();
    }

    pub(super) fn is_unary_op(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Plus
                | SyntaxKind::Minus
                | SyntaxKind::PlusPlus
                | SyntaxKind::MinusMinus
                | SyntaxKind::Bang
                | SyntaxKind::Tilde
        )
    }

    pub(super) fn parse_unary_op(&mut self) {
        self.node(SyntaxKind::UnaryOp, |p| {
            if p.peek_kind().is_some_and(Self::is_unary_op) {
                p.bump();
            } else {
                p.error("expected unary operator");
            }
        });
    }

    pub(super) fn parse_postfix_concrete(&mut self) {
        let start = self.children_len();
        self.parse_primary_concrete();
        loop {
            match self.peek_kind() {
                Some(SyntaxKind::LParen) => {
                    let children = self.take_children_from(start);
                    let callee = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::CallExpr,
                        vec![SyntaxElement::Node(callee)],
                    );
                    self.parse_arg_list();
                    self.finish_node();
                }
                Some(SyntaxKind::Dot) => {
                    let children = self.take_children_from(start);
                    let receiver = self.make_node(SyntaxKind::Expr, children);
                    if self.nth_sig_kind(1) == Some(SyntaxKind::KwNew) {
                        self.start_node_with_children(
                            SyntaxKind::NewExpr,
                            vec![SyntaxElement::Node(receiver)],
                        );
                        self.bump();
                        self.bump();
                        self.parse_base_type_ref();
                        self.parse_arg_list();
                        if self.at(SyntaxKind::LBrace) {
                            self.parse_class_body();
                        }
                        self.finish_node();
                        continue;
                    }
                    self.start_node_with_children(
                        SyntaxKind::FieldAccessExpr,
                        vec![SyntaxElement::Node(receiver)],
                    );
                    self.bump();
                    if self.at(SyntaxKind::Lt) {
                        self.parse_type_args();
                    }
                    if self.at(SyntaxKind::KwClass)
                        || self.at(SyntaxKind::KwThis)
                        || self.at(SyntaxKind::KwSuper)
                    {
                        self.node(SyntaxKind::NameExpr, |p| {
                            p.bump();
                        });
                    } else {
                        self.expect_ident();
                    }
                    self.finish_node();
                }
                Some(SyntaxKind::LBracket) => {
                    let children = self.take_children_from(start);
                    let array = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::ArrayAccessExpr,
                        vec![SyntaxElement::Node(array)],
                    );
                    self.bump();
                    self.parse_expr();
                    self.expect(SyntaxKind::RBracket);
                    self.finish_node();
                }
                Some(SyntaxKind::PlusPlus | SyntaxKind::MinusMinus) => {
                    let children = self.take_children_from(start);
                    let operand = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::PostfixExpr,
                        vec![SyntaxElement::Node(operand)],
                    );
                    self.parse_postfix_op();
                    self.finish_node();
                }
                Some(SyntaxKind::ColonColon) => {
                    let children = self.take_children_from(start);
                    let receiver = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::MethodRefExpr,
                        vec![SyntaxElement::Node(receiver)],
                    );
                    self.bump();
                    if self.at(SyntaxKind::Lt) {
                        self.parse_type_args();
                    }
                    if self.at(SyntaxKind::KwNew) {
                        self.bump();
                    } else {
                        self.expect_ident();
                    }
                    self.finish_node();
                }
                _ => break,
            }
        }
    }

    pub(super) fn parse_postfix_op(&mut self) {
        self.node(SyntaxKind::PostfixOp, |p| {
            if p.at(SyntaxKind::PlusPlus) || p.at(SyntaxKind::MinusMinus) {
                p.bump();
            } else {
                p.error("expected `++` or `--`");
            }
        });
    }
}
