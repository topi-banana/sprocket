use alloc::string::String;
use alloc::vec::Vec;

use sprocket_cst::TextRange;

use crate::ty::Ty;

/// A type diagnostic produced by inference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError {
    pub message: String,
    pub range: TextRange,
    pub code: &'static str,
}

impl TypeError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>, range: TextRange) -> Self {
        Self {
            code,
            message: message.into(),
            range,
        }
    }
}

/// Result of type inference over a compilation unit.
#[derive(Debug, Clone, Default)]
pub struct InferResult {
    pub diagnostics: Vec<TypeError>,
    pub expression_types: Vec<(TextRange, Ty)>,
}

impl InferResult {
    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.diagnostics.is_empty()
    }

    #[must_use]
    pub fn type_at(&self, offset: usize) -> Option<&Ty> {
        self.expression_types
            .iter()
            .find(|(range, _)| range.contains(offset))
            .map(|(_, ty)| ty)
    }
}
