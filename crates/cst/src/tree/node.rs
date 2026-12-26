use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::element::SyntaxElement;
use super::iter::{DescendantTokens, Descendants};
use super::range::TextRange;
use super::token::SyntaxToken;
use crate::SyntaxKind;

/// Node in the lossless concrete syntax tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SyntaxNode {
    kind: SyntaxKind,
    children: Vec<SyntaxElement>,
    range: TextRange,
}

impl SyntaxNode {
    pub(crate) fn new(kind: SyntaxKind, children: Vec<SyntaxElement>, range: TextRange) -> Self {
        Self {
            kind,
            children,
            range,
        }
    }

    #[must_use]
    pub const fn kind(&self) -> SyntaxKind {
        self.kind
    }

    #[must_use]
    pub const fn range(&self) -> TextRange {
        self.range
    }

    #[must_use]
    pub const fn text_range(&self) -> TextRange {
        self.range
    }

    #[must_use]
    pub fn children(&self) -> &[SyntaxElement] {
        &self.children
    }

    #[must_use]
    pub fn child_node(&self, kind: SyntaxKind) -> Option<SyntaxNode> {
        self.children.iter().find_map(|child| match child {
            SyntaxElement::Node(node) if node.kind == kind => Some(node.clone()),
            _ => None,
        })
    }

    #[must_use]
    pub fn child_token(&self, kind: SyntaxKind) -> Option<SyntaxToken> {
        self.children.iter().find_map(|child| match child {
            SyntaxElement::Token(token) if token.kind() == kind => Some(token.clone()),
            _ => None,
        })
    }

    #[must_use]
    pub fn children_nodes(&self, kind: SyntaxKind) -> Vec<SyntaxNode> {
        self.children
            .iter()
            .filter_map(|child| match child {
                SyntaxElement::Node(node) if node.kind == kind => Some(node.clone()),
                _ => None,
            })
            .collect()
    }

    #[must_use]
    pub fn children_tokens(&self, kind: SyntaxKind) -> Vec<SyntaxToken> {
        self.children
            .iter()
            .filter_map(|child| match child {
                SyntaxElement::Token(token) if token.kind() == kind => Some(token.clone()),
                _ => None,
            })
            .collect()
    }

    #[must_use]
    pub fn first_token(&self) -> Option<SyntaxToken> {
        for child in &self.children {
            match child {
                SyntaxElement::Token(token) => return Some(token.clone()),
                SyntaxElement::Node(node) => {
                    if let Some(token) = node.first_token() {
                        return Some(token);
                    }
                }
            }
        }
        None
    }

    #[must_use]
    pub fn first_child_node(&self) -> Option<&SyntaxNode> {
        self.children.iter().find_map(SyntaxElement::as_node)
    }

    #[must_use]
    pub fn descendants(&self) -> Descendants<'_> {
        Descendants::new(self)
    }

    #[must_use]
    pub fn descendant_tokens(&self) -> DescendantTokens<'_> {
        DescendantTokens::new(self)
    }

    #[must_use]
    pub fn first_descendant_node(&self, kind: SyntaxKind) -> Option<SyntaxNode> {
        self.descendants().find(|node| node.kind == kind).cloned()
    }

    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        self.write_text(&mut text);
        text
    }

    pub fn write_text(&self, out: &mut String) {
        for child in &self.children {
            match child {
                SyntaxElement::Node(node) => node.write_text(out),
                SyntaxElement::Token(token) => out.push_str(token.text()),
            }
        }
    }

    #[must_use]
    pub fn token_at_offset(&self, offset: usize) -> Option<SyntaxToken> {
        self.descendant_tokens()
            .find(|token| token.range().contains(offset))
            .cloned()
    }

    #[must_use]
    pub fn debug_tree(&self) -> String {
        let mut out = String::new();
        self.write_debug_tree(&mut out, 0);
        out
    }

    fn write_debug_tree(&self, out: &mut String, depth: usize) {
        for _ in 0..depth {
            out.push_str("  ");
        }
        out.push_str(&format!("{:?}@{:?}\n", self.kind, self.range));
        for child in &self.children {
            match child {
                SyntaxElement::Node(node) => node.write_debug_tree(out, depth + 1),
                SyntaxElement::Token(token) => {
                    for _ in 0..=depth {
                        out.push_str("  ");
                    }
                    out.push_str(&format!("{:?} {:?}\n", token.kind(), token.text()));
                }
            }
        }
    }
}
