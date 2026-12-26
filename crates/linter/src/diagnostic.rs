use alloc::format;
use alloc::string::String;

use sprocket_cst::TextRange;

/// Diagnostic severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// A lint diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintDiagnostic {
    pub rule: &'static str,
    pub message: String,
    pub range: TextRange,
    pub severity: Severity,
}

impl LintDiagnostic {
    pub(crate) fn new(
        rule: &'static str,
        message: String,
        range: TextRange,
        severity: Severity,
    ) -> Self {
        Self {
            rule,
            message,
            range,
            severity,
        }
    }
}

pub(crate) fn sort_diagnostics(diagnostics: &mut [LintDiagnostic]) {
    diagnostics.sort_by(|left, right| {
        left.range
            .start()
            .cmp(&right.range.start())
            .then_with(|| left.rule.cmp(right.rule))
    });
}

/// Format a diagnostic with rule and severity for CLI output.
#[must_use]
pub fn render_diagnostic(diagnostic: &LintDiagnostic) -> String {
    let severity = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
    };
    format!(
        "{}:{}-{}: {}: {} [{}]",
        diagnostic.range.start(),
        diagnostic.range.start(),
        diagnostic.range.end(),
        severity,
        diagnostic.message,
        diagnostic.rule
    )
}
