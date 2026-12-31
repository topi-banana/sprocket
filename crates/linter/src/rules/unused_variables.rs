use alloc::format;
use alloc::vec::Vec;

use sprocket_types::{Analysis, FileId, SymbolKind};

use crate::diagnostic::{LintDiagnostic, Severity};

/// Report local variables that have no reference pointing at their symbol.
///
/// Resolution is symbol-based, so shadowed variables, field accesses, and
/// same-named declarations in unrelated scopes are not treated as references.
pub(crate) fn check_unused_variables(
    analysis: &Analysis,
    file: FileId,
    diagnostics: &mut Vec<LintDiagnostic>,
) {
    for symbol in analysis.symbols() {
        if symbol.file != file || symbol.kind != SymbolKind::LocalVariable {
            continue;
        }
        if symbol.name.starts_with('_') || symbol.name.is_empty() {
            continue;
        }
        if analysis.reference_count(symbol.id) > 0 {
            continue;
        }
        diagnostics.push(LintDiagnostic::new(
            "unused-variable",
            format!("variable `{}` is never used", symbol.name),
            symbol.name_range,
            Severity::Warning,
        ));
    }
}
