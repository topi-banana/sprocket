use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, TextRange};

use crate::diagnostic::{LintDiagnostic, Severity};

pub(crate) fn check_unused_variables(root: &SyntaxNode, diagnostics: &mut Vec<LintDiagnostic>) {
    for node in root.descendants() {
        if !matches!(
            node.kind(),
            SyntaxKind::MethodDecl | SyntaxKind::ConstructorDecl | SyntaxKind::InitializerBlock
        ) {
            continue;
        }
        let Some(body) = node.child_node(SyntaxKind::Block) else {
            continue;
        };
        let mut declarations: BTreeMap<String, TextRange> = BTreeMap::new();
        collect_local_declarations(&body, &mut declarations);
        let mut used: BTreeMap<String, usize> = BTreeMap::new();
        for descendant in body.descendants() {
            if descendant.kind() == SyntaxKind::NameExpr {
                if let Some(token) = descendant.child_token(SyntaxKind::Ident) {
                    *used.entry(token.text().to_string()).or_default() += 1;
                }
            }
            if descendant.kind() == SyntaxKind::FieldAccessExpr {
                // `this.field` is not a local usage, only the receiver is; the
                // member token is a direct child of FieldAccessExpr.
                // NameExpr descendants are already counted above.
            }
        }
        for (name, range) in declarations {
            if name.starts_with('_') || used.contains_key(&name) {
                continue;
            }
            diagnostics.push(LintDiagnostic::new(
                "unused-variable",
                format!("variable `{name}` is never used"),
                range,
                Severity::Warning,
            ));
        }
    }
}

fn collect_local_declarations(node: &SyntaxNode, out: &mut BTreeMap<String, TextRange>) {
    for child in node.children() {
        let Some(child) = child.as_node() else {
            continue;
        };
        match child.kind() {
            SyntaxKind::LocalVarDeclStmt | SyntaxKind::LocalVarDeclNoSemi => {
                if let Some(decls) = child.child_node(SyntaxKind::VarDeclList) {
                    for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
                        if let Some(token) = declarator.child_token(SyntaxKind::Ident) {
                            out.insert(token.text().to_string(), token.range());
                        }
                    }
                }
            }
            SyntaxKind::EnhancedForStmt => {
                if let Some(token) = child.child_token(SyntaxKind::Ident) {
                    out.insert(token.text().to_string(), token.range());
                }
            }
            SyntaxKind::CatchClause => {
                if let Some(token) = child.child_token(SyntaxKind::Ident) {
                    out.insert(token.text().to_string(), token.range());
                }
            }
            _ => {}
        }
        // Do not descend into nested type/method declarations, but do descend
        // into statements, blocks, loops, and expressions.
        if !matches!(
            child.kind(),
            SyntaxKind::MethodDecl
                | SyntaxKind::ConstructorDecl
                | SyntaxKind::TypeDecl
                | SyntaxKind::ClassDecl
        ) {
            collect_local_declarations(child, out);
        }
    }
}
