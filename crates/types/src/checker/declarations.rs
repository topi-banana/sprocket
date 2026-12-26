use alloc::string::ToString;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::Checker;
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn check_units(&mut self) {
        for decl in self.declared_types.clone() {
            self.check_type_decl(&decl);
        }
    }

    fn check_type_decl(&mut self, decl: &SyntaxNode) {
        let Some(concrete) = decl.first_child_node() else {
            return;
        };
        let Some(name) = concrete.child_token(SyntaxKind::Ident) else {
            return;
        };
        let name = name.text().to_string();
        let previous_class = self.current_class.replace(name);
        if concrete.kind() == SyntaxKind::RecordDecl {
            if let Some(params) = concrete.child_node(SyntaxKind::ParamList) {
                self.push_scope();
                for param in params.children_nodes(SyntaxKind::Param) {
                    self.declare_param(&param);
                }
                self.pop_scope();
            }
        }
        let body = concrete
            .child_node(SyntaxKind::ClassBody)
            .or_else(|| concrete.child_node(SyntaxKind::EnumBody));
        if let Some(body) = body {
            self.check_class_body(&body);
        }
        self.current_class = previous_class;
    }

    fn check_class_body(&mut self, body: &SyntaxNode) {
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(member_node) = member.first_child_node() else {
                continue;
            };
            match member_node.kind() {
                SyntaxKind::FieldDecl => self.check_field_decl(member_node),
                SyntaxKind::MethodDecl => self.check_method_decl(member_node),
                SyntaxKind::ConstructorDecl => self.check_constructor_decl(member_node),
                SyntaxKind::InitializerBlock => {
                    if let Some(block) = member_node.child_node(SyntaxKind::Block) {
                        self.push_scope();
                        self.check_block(&block);
                        self.pop_scope();
                    }
                }
                SyntaxKind::TypeDecl => self.check_type_decl(member_node),
                _ => {}
            }
        }
    }

    fn check_field_decl(&mut self, field: &SyntaxNode) {
        let ty = field
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let Some(decls) = field.child_node(SyntaxKind::VarDeclList) else {
            return;
        };
        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
            if let Some(init) = declarator.child_node(SyntaxKind::Expr) {
                let init_ty = self.infer_expr(&init);
                self.check_assignable(
                    &ty,
                    &init_ty,
                    &init,
                    "incompatible types in field initializer",
                );
            }
        }
    }

    fn check_method_decl(&mut self, method: &SyntaxNode) {
        let return_ty = method
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let previous_return = self.current_return.replace(return_ty);
        self.push_scope();
        if let Some(params) = method.child_node(SyntaxKind::ParamList) {
            for param in params.children_nodes(SyntaxKind::Param) {
                self.declare_param(&param);
            }
        }
        if let Some(body) = method.child_node(SyntaxKind::Block) {
            self.check_block(&body);
        }
        self.pop_scope();
        self.current_return = previous_return;
    }

    fn check_constructor_decl(&mut self, constructor: &SyntaxNode) {
        let previous_return = self.current_return.take();
        self.push_scope();
        if let Some(params) = constructor.child_node(SyntaxKind::ParamList) {
            for param in params.children_nodes(SyntaxKind::Param) {
                self.declare_param(&param);
            }
        }
        if let Some(body) = constructor.child_node(SyntaxKind::Block) {
            self.check_block(&body);
        }
        self.pop_scope();
        self.current_return = previous_return;
    }

    pub(super) fn declare_param(&mut self, param: &SyntaxNode) {
        let ty = param
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        if let Some(name) = param.child_token(SyntaxKind::Ident) {
            self.declare(name.text().to_string(), ty);
        }
    }
}
