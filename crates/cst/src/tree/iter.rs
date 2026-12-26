use alloc::vec;
use alloc::vec::Vec;

use super::element::SyntaxElement;
use super::node::SyntaxNode;
use super::token::SyntaxToken;

/// Pre-order iterator over syntax nodes, including the root.
pub struct Descendants<'a> {
    stack: Vec<&'a SyntaxNode>,
}

impl<'a> Descendants<'a> {
    pub(super) fn new(root: &'a SyntaxNode) -> Self {
        Self { stack: vec![root] }
    }
}

impl<'a> Iterator for Descendants<'a> {
    type Item = &'a SyntaxNode;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.stack.pop()?;
        for child in node.children().iter().rev() {
            if let SyntaxElement::Node(child) = child {
                self.stack.push(child);
            }
        }
        Some(node)
    }
}

/// Pre-order iterator over tokens in a syntax subtree.
pub struct DescendantTokens<'a> {
    stack: Vec<(&'a SyntaxNode, usize)>,
}

impl<'a> DescendantTokens<'a> {
    pub(super) fn new(root: &'a SyntaxNode) -> Self {
        Self {
            stack: vec![(root, 0)],
        }
    }
}

impl<'a> Iterator for DescendantTokens<'a> {
    type Item = &'a SyntaxToken;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (node, index) = *self.stack.last()?;
            let Some(child) = node.children().get(index) else {
                self.stack.pop();
                continue;
            };
            if let Some(entry) = self.stack.last_mut() {
                entry.1 += 1;
            }
            match child {
                SyntaxElement::Token(token) => return Some(token),
                SyntaxElement::Node(node) => self.stack.push((node, 0)),
            }
        }
    }
}
