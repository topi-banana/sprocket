use alloc::string::String;

use sprocket_cst::TextRange;

/// A semantic diagnostic produced by the shared analyzer.
///
/// Diagnostics are intentionally kept separate from resolution facts
/// ([`crate::ide::Occurrence`], [`crate::ide::Symbol`], scopes, and expression
/// types) so tools can choose whether and how to surface errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub range: TextRange,
}

impl Diagnostic {
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>, range: TextRange) -> Self {
        Self {
            code,
            message: message.into(),
            range,
        }
    }
}
