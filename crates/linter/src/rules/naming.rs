use alloc::format;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use crate::diagnostic::{LintDiagnostic, Severity};

pub(crate) fn check_naming(root: &SyntaxNode, diagnostics: &mut Vec<LintDiagnostic>) {
    for node in root.descendants() {
        match node.kind() {
            SyntaxKind::TypeDecl => {
                let Some(concrete) = node.first_child_node() else {
                    continue;
                };
                if !matches!(
                    concrete.kind(),
                    SyntaxKind::ClassDecl
                        | SyntaxKind::InterfaceDecl
                        | SyntaxKind::EnumDecl
                        | SyntaxKind::RecordDecl
                        | SyntaxKind::AnnotationTypeDecl
                ) {
                    continue;
                }
                if let Some(token) = concrete.child_token(SyntaxKind::Ident) {
                    let name = token.text();
                    if !is_pascal_case(name) {
                        diagnostics.push(LintDiagnostic::new(
                            "naming",
                            format!("type name `{name}` should use UpperCamelCase"),
                            token.range(),
                            Severity::Warning,
                        ));
                    }
                }
            }
            SyntaxKind::MethodDecl => {
                if let Some(token) = node.child_token(SyntaxKind::Ident) {
                    let name = token.text();
                    if !is_lower_camel_case(name) {
                        diagnostics.push(LintDiagnostic::new(
                            "naming",
                            format!("method name `{name}` should use lowerCamelCase"),
                            token.range(),
                            Severity::Warning,
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn is_pascal_case(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_uppercase() && !name.contains('_')
}

fn is_lower_camel_case(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_lowercase() && !name.contains('_')
}
