use alloc::format;
use alloc::string::ToString;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::Checker;
use crate::diagnostic::TypeError;
use crate::helpers::non_trivia_text;
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn check_block(&mut self, block: &SyntaxNode) {
        for statement in block.children_nodes(SyntaxKind::Statement) {
            self.check_statement(&statement);
        }
    }

    pub(super) fn check_statement(&mut self, statement: &SyntaxNode) {
        let Some(node) = statement.first_child_node() else {
            return;
        };
        match node.kind() {
            SyntaxKind::Block => {
                self.push_scope();
                self.check_block(node);
                self.pop_scope();
            }
            SyntaxKind::LocalVarDeclStmt | SyntaxKind::LocalVarDeclNoSemi => {
                self.check_local_var_decl(node);
            }
            SyntaxKind::ExprStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::IfStmt => self.check_if(node),
            SyntaxKind::WhileStmt => self.check_while(node),
            SyntaxKind::DoWhileStmt => self.check_do_while(node),
            SyntaxKind::ForStmt => self.check_for(node),
            SyntaxKind::EnhancedForStmt => self.check_enhanced_for(node),
            SyntaxKind::ReturnStmt => self.check_return(node),
            SyntaxKind::ThrowStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::TryStmt => self.check_try(node),
            SyntaxKind::SwitchStmt => self.check_switch(node),
            SyntaxKind::SynchronizedStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
                if let Some(body) = node.child_node(SyntaxKind::Block) {
                    self.push_scope();
                    self.check_block(&body);
                    self.pop_scope();
                }
            }
            SyntaxKind::AssertStmt => {
                let mut exprs = node.children_nodes(SyntaxKind::Expr);
                for expr in exprs.drain(..) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::YieldStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::LabeledStmt => {
                for child in node.children_nodes(SyntaxKind::Statement) {
                    self.check_statement(&child);
                }
            }
            _ => {}
        }
    }

    pub(super) fn check_local_var_decl(&mut self, node: &SyntaxNode) {
        let declared = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let is_var = node
            .child_node(SyntaxKind::TypeRef)
            .is_some_and(|ty| non_trivia_text(&ty) == "var");
        let Some(decls) = node.child_node(SyntaxKind::VarDeclList) else {
            return;
        };
        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
            let mut ty = declared.clone();
            if let Some(init) = declarator.child_node(SyntaxKind::Expr) {
                let init_ty = self.infer_expr(&init);
                if is_var {
                    ty = init_ty.clone();
                } else {
                    self.check_assignable(
                        &declared,
                        &init_ty,
                        &init,
                        "incompatible types in variable initializer",
                    );
                }
            }
            if let Some(name) = declarator.child_token(SyntaxKind::Ident) {
                self.declare(name.text().to_string(), ty);
            }
        }
    }

    pub(super) fn check_condition(&mut self, expr: &SyntaxNode) {
        let ty = self.infer_expr(expr);
        if !ty.is_unknown() && !ty.is_boolean() && !matches!(ty, Ty::Boolean) {
            self.diagnostics.push(TypeError::new(
                "E0001",
                format!("incompatible types: {} cannot be converted to boolean", ty),
                expr.range(),
            ));
        }
    }

    fn check_return(&mut self, node: &SyntaxNode) {
        let Some(expected) = self.current_return.clone() else {
            return;
        };
        if expected == Ty::Void {
            if let Some(value) = node.child_node(SyntaxKind::Expr) {
                self.infer_expr(&value);
                self.diagnostics.push(TypeError::new(
                    "E0002",
                    "incompatible types: unexpected return value",
                    node.range(),
                ));
            }
            return;
        }
        match node.child_node(SyntaxKind::Expr) {
            Some(value) => {
                let found = self.infer_expr(&value);
                self.check_assignable(
                    &expected,
                    &found,
                    &value,
                    "incompatible types in return statement",
                );
            }
            None => {
                self.diagnostics.push(TypeError::new(
                    "E0003",
                    format!("missing return value: expected {}", expected),
                    node.range(),
                ));
            }
        }
    }
}
