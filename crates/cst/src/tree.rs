use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::SyntaxKind;

/// Byte range in the original source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct TextRange {
    start: usize,
    end: usize,
}

impl TextRange {
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    #[must_use]
    pub const fn start(self) -> usize {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> usize {
        self.end
    }

    #[must_use]
    pub const fn len(self) -> usize {
        self.end - self.start
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }

    #[must_use]
    pub const fn contains(self, offset: usize) -> bool {
        self.start <= offset && offset < self.end
    }
}

/// Token in the concrete syntax tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SyntaxToken {
    kind: SyntaxKind,
    text: String,
    range: TextRange,
}

impl SyntaxToken {
    pub(crate) fn new(kind: SyntaxKind, text: String, range: TextRange) -> Self {
        Self { kind, text, range }
    }

    #[must_use]
    pub const fn kind(&self) -> SyntaxKind {
        self.kind
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub const fn range(&self) -> TextRange {
        self.range
    }

    #[must_use]
    pub const fn text_range(&self) -> TextRange {
        self.range
    }
}

/// Element of a syntax node: either a child node or a token.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SyntaxElement {
    Node(SyntaxNode),
    Token(SyntaxToken),
}

impl SyntaxElement {
    #[must_use]
    pub const fn kind(&self) -> SyntaxKind {
        match self {
            Self::Node(node) => node.kind(),
            Self::Token(token) => token.kind(),
        }
    }

    #[must_use]
    pub const fn range(&self) -> TextRange {
        match self {
            Self::Node(node) => node.range(),
            Self::Token(token) => token.range(),
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Node(node) => node.text(),
            Self::Token(token) => token.text().into(),
        }
    }

    #[must_use]
    pub const fn as_node(&self) -> Option<&SyntaxNode> {
        match self {
            Self::Node(node) => Some(node),
            Self::Token(_) => None,
        }
    }

    #[must_use]
    pub const fn as_token(&self) -> Option<&SyntaxToken> {
        match self {
            Self::Node(_) => None,
            Self::Token(token) => Some(token),
        }
    }
}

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
            SyntaxElement::Token(token) if token.kind == kind => Some(token.clone()),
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
                SyntaxElement::Token(token) if token.kind == kind => Some(token.clone()),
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
        Descendants { stack: vec![self] }
    }

    #[must_use]
    pub fn descendant_tokens(&self) -> DescendantTokens<'_> {
        DescendantTokens {
            stack: vec![(self, 0)],
        }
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
                SyntaxElement::Token(token) => out.push_str(&token.text),
            }
        }
    }

    #[must_use]
    pub fn token_at_offset(&self, offset: usize) -> Option<SyntaxToken> {
        self.descendant_tokens()
            .find(|token| token.range.contains(offset))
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
                    out.push_str(&format!("{:?} {:?}\n", token.kind, token.text));
                }
            }
        }
    }
}

/// Pre-order iterator over syntax nodes, including the root.
pub struct Descendants<'a> {
    stack: Vec<&'a SyntaxNode>,
}

impl<'a> Iterator for Descendants<'a> {
    type Item = &'a SyntaxNode;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.stack.pop()?;
        for child in node.children.iter().rev() {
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

impl<'a> Iterator for DescendantTokens<'a> {
    type Item = &'a SyntaxToken;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (node, index) = *self.stack.last()?;
            let Some(child) = node.children.get(index) else {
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
