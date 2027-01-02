use alloc::vec::Vec;

use sprocket_cst::TextRange;

use crate::{Analysis, FileId, Ty, TypeError};

/// Result of type inference over a compilation unit.
#[derive(Debug, Clone, Default)]
pub struct InferResult {
    pub diagnostics: Vec<TypeError>,
    pub expression_types: Vec<(TextRange, Ty)>,
}

impl InferResult {
    #[must_use]
    pub(crate) fn from_analysis(analysis: Analysis) -> Self {
        let file = FileId(0);
        let diagnostics = analysis.diagnostics_in_file(file).cloned().collect();
        let expression_types = analysis
            .expression_types_in_file(file)
            .map(|entry| (entry.range, entry.ty.clone()))
            .collect();
        Self {
            diagnostics,
            expression_types,
        }
    }

    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.diagnostics.is_empty()
    }

    #[must_use]
    pub fn type_at(&self, offset: usize) -> Option<&Ty> {
        self.expression_types
            .iter()
            .filter(|(range, _)| range.contains(offset))
            .min_by_key(|(range, _)| range.len())
            .map(|(_, ty)| ty)
    }
}
