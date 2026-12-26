use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use crate::diagnostic::{LintDiagnostic, Severity};

pub(crate) fn check_empty_blocks(root: &SyntaxNode, diagnostics: &mut Vec<LintDiagnostic>) {
    for node in root.descendants() {
        if node.kind() != SyntaxKind::Block {
            continue;
        }
        let has_content = node.children().iter().any(|child| match child {
            sprocket_cst::SyntaxElement::Node(child) => child.kind() != SyntaxKind::Error,
            sprocket_cst::SyntaxElement::Token(_) => false,
        });
        if !has_content {
            diagnostics.push(LintDiagnostic::new(
                "empty-block",
                "empty block".into(),
                node.range(),
                Severity::Warning,
            ));
        }
    }
}
