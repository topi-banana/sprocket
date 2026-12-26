//! Expression parsing: assignment, ternary, and binary operators.

use alloc::vec;

use super::Parser;
use crate::{SyntaxElement, SyntaxKind};

impl<'a> Parser<'a> {
    pub(super) fn parse_expr(&mut self) {
        self.start_node(SyntaxKind::Expr);
        self.parse_assignment_inner();
        self.finish_node();
    }

    pub(super) fn parse_assignment_inner(&mut self) {
        let start = self.children_len();
        self.parse_ternary_inner();
        if self.peek_kind().is_some_and(Self::is_assign_op) {
            let children = self.take_children_from(start);
            let lhs = self.make_node(SyntaxKind::Expr, children);
            self.start_node_with_children(
                SyntaxKind::AssignmentExpr,
                vec![SyntaxElement::Node(lhs)],
            );
            self.parse_assign_op();
            self.parse_expr();
            self.finish_node();
        }
    }

    pub(super) fn is_assign_op(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Eq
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
        )
    }

    pub(super) fn parse_assign_op(&mut self) {
        self.node(SyntaxKind::AssignOp, |p| {
            if p.peek_kind().is_some_and(Self::is_assign_op) {
                p.bump();
            } else {
                p.error("expected assignment operator");
            }
        });
    }

    pub(super) fn parse_ternary_inner(&mut self) {
        let start = self.children_len();
        self.parse_binary_inner(1);
        if self.at(SyntaxKind::Question) {
            let children = self.take_children_from(start);
            let cond = self.make_node(SyntaxKind::Expr, children);
            self.start_node_with_children(SyntaxKind::TernaryExpr, vec![SyntaxElement::Node(cond)]);
            self.bump();
            self.parse_expr();
            self.expect(SyntaxKind::Colon);
            self.parse_expr();
            self.finish_node();
        }
    }

    pub(super) fn binary_precedence(kind: SyntaxKind) -> Option<u8> {
        Some(match kind {
            SyntaxKind::PipePipe => 1,
            SyntaxKind::AmpAmp => 2,
            SyntaxKind::Pipe => 3,
            SyntaxKind::Caret => 4,
            SyntaxKind::Amp => 5,
            SyntaxKind::EqEq | SyntaxKind::BangEq => 6,
            SyntaxKind::Lt | SyntaxKind::Gt | SyntaxKind::LtEq | SyntaxKind::GtEq => 7,
            SyntaxKind::Shl | SyntaxKind::Shr | SyntaxKind::Ushr => 8,
            SyntaxKind::Plus | SyntaxKind::Minus => 9,
            SyntaxKind::Star | SyntaxKind::Slash | SyntaxKind::Percent => 10,
            _ => return None,
        })
    }

    pub(super) fn parse_binary_inner(&mut self, min_precedence: u8) {
        let start = self.children_len();
        self.parse_unary_concrete();
        loop {
            if self.at(SyntaxKind::KwInstanceof) && min_precedence <= 7 {
                let children = self.take_children_from(start);
                let value = self.make_node(SyntaxKind::Expr, children);
                self.start_node_with_children(
                    SyntaxKind::InstanceofExpr,
                    vec![SyntaxElement::Node(value)],
                );
                self.bump();
                self.parse_type_ref();
                self.finish_node();
                continue;
            }
            let Some(kind) = self.peek_kind() else {
                break;
            };
            let Some(precedence) = Self::binary_precedence(kind) else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            let children = self.take_children_from(start);
            let lhs = self.make_node(SyntaxKind::Expr, children);
            self.start_node_with_children(SyntaxKind::BinaryExpr, vec![SyntaxElement::Node(lhs)]);
            self.parse_binary_op();
            self.start_node(SyntaxKind::Expr);
            self.parse_binary_inner(precedence + 1);
            self.finish_node();
            self.finish_node();
        }
    }

    pub(super) fn parse_binary_op(&mut self) {
        self.node(SyntaxKind::BinaryOp, |p| {
            if p.peek_kind()
                .is_some_and(|kind| Self::binary_precedence(kind).is_some())
            {
                p.bump();
            } else {
                p.error("expected binary operator");
            }
        });
    }
}
