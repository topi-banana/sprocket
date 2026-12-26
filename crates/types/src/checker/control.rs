use alloc::string::ToString;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::Checker;
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn check_if(&mut self, node: &SyntaxNode) {
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        for statement in node.children_nodes(SyntaxKind::Statement) {
            self.check_statement(&statement);
        }
        if let Some(else_clause) = node.child_node(SyntaxKind::ElseClause) {
            for statement in else_clause.children_nodes(SyntaxKind::Statement) {
                self.check_statement(&statement);
            }
        }
    }

    pub(super) fn check_while(&mut self, node: &SyntaxNode) {
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
    }

    pub(super) fn check_do_while(&mut self, node: &SyntaxNode) {
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
    }

    pub(super) fn check_for(&mut self, node: &SyntaxNode) {
        self.push_scope();
        if let Some(init) = node.child_node(SyntaxKind::ForInit) {
            if let Some(decl) = init.child_node(SyntaxKind::LocalVarDeclNoSemi) {
                self.check_local_var_decl(&decl);
            } else if let Some(list) = init.child_node(SyntaxKind::ExprList) {
                for expr in list.children_nodes(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
        }
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        for list in node.children_nodes(SyntaxKind::ExprList) {
            for expr in list.children_nodes(SyntaxKind::Expr) {
                self.infer_expr(&expr);
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
        self.pop_scope();
    }

    pub(super) fn check_enhanced_for(&mut self, node: &SyntaxNode) {
        self.push_scope();
        let declared = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let iterable_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |expr| self.infer_expr(&expr));
        let element_ty = match iterable_ty {
            Ty::Array(element) => *element,
            _ => declared.clone(),
        };
        if let Some(name) = node.child_token(SyntaxKind::Ident) {
            self.declare(name.text().to_string(), element_ty);
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
        self.pop_scope();
    }

    pub(super) fn check_try(&mut self, node: &SyntaxNode) {
        self.push_scope();
        if let Some(resources) = node.child_node(SyntaxKind::ResourceList) {
            for resource in resources.children_nodes(SyntaxKind::Resource) {
                if let Some(inner) = resource.first_child_node() {
                    if inner.kind() == SyntaxKind::LocalVarDeclNoSemi {
                        self.check_local_var_decl(inner);
                    } else if inner.kind() == SyntaxKind::Expr {
                        self.infer_expr(inner);
                    }
                }
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::Block) {
            self.check_block(&body);
        }
        self.pop_scope();
        for catch in node.children_nodes(SyntaxKind::CatchClause) {
            self.push_scope();
            if let Some(name) = catch.child_token(SyntaxKind::Ident) {
                let ty = catch
                    .child_node(SyntaxKind::TypeList)
                    .and_then(|list| list.child_node(SyntaxKind::TypeRef))
                    .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                self.declare(name.text().to_string(), ty);
            }
            if let Some(body) = catch.child_node(SyntaxKind::Block) {
                self.check_block(&body);
            }
            self.pop_scope();
        }
        if let Some(finally) = node.child_node(SyntaxKind::FinallyClause) {
            if let Some(body) = finally.child_node(SyntaxKind::Block) {
                self.push_scope();
                self.check_block(&body);
                self.pop_scope();
            }
        }
    }

    pub(super) fn check_switch(&mut self, node: &SyntaxNode) {
        if let Some(selector) = node.child_node(SyntaxKind::Expr) {
            self.infer_expr(&selector);
        }
        self.push_scope();
        for case in node.children_nodes(SyntaxKind::SwitchCase) {
            if let Some(label) = case.child_node(SyntaxKind::SwitchLabel) {
                for expr in label.children_nodes(SyntaxKind::ExprList) {
                    for item in expr.children_nodes(SyntaxKind::Expr) {
                        self.infer_expr(&item);
                    }
                }
            }
            for statement in case.children_nodes(SyntaxKind::Statement) {
                self.check_statement(&statement);
            }
        }
        self.pop_scope();
    }
}
