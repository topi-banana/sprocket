use alloc::string::String;

use super::range::TextRange;
use crate::SyntaxKind;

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
