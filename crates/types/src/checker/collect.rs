use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::{Checker, ClassInfo, MethodSig};
use crate::helpers::non_trivia_text;
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn collect_imports_and_classes(&mut self) {
        for node in self.root.descendants() {
            if node.kind() == SyntaxKind::ImportDecl {
                let path = node
                    .child_node(SyntaxKind::ImportPath)
                    .map(|path| non_trivia_text(&path))
                    .unwrap_or_default();
                if let Some(prefix) = path.strip_suffix(".*") {
                    self.wildcard_imports.push(prefix.to_string());
                } else if let Some((_, simple)) = path.rsplit_once('.') {
                    self.imports.insert(simple.to_string(), path.clone());
                }
            }
        }
        // Collect all declared types (including nested types).
        let mut pending = Vec::new();
        collect_type_decls(self.root, &mut pending);
        self.declared_types = pending;
        for decl in &self.declared_types {
            let Some(concrete) = decl.first_child_node() else {
                continue;
            };
            let Some(name) = concrete.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let name = name.text().to_string();
            let info = self.collect_class_info(concrete, &name);
            self.classes.insert(name, info);
        }
    }

    fn collect_class_info(&self, concrete: &SyntaxNode, _class_name: &str) -> ClassInfo {
        let mut info = ClassInfo::default();
        if let Some(extends) = concrete.child_node(SyntaxKind::ExtendsClause) {
            if let Some(ty) = extends.child_node(SyntaxKind::TypeRef) {
                if let Ty::Class(name) = self.resolve_type_ref_node(&ty) {
                    info.super_name = Some(name);
                }
            }
        }
        let body = concrete.child_node(SyntaxKind::ClassBody).or_else(|| {
            concrete
                .child_node(SyntaxKind::EnumBody)
                .and_then(|body| body.child_node(SyntaxKind::ClassBody))
        });
        let Some(body) = body else {
            return info;
        };
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(member_node) = member.first_child_node() else {
                continue;
            };
            match member_node.kind() {
                SyntaxKind::FieldDecl => {
                    let ty = member_node
                        .child_node(SyntaxKind::TypeRef)
                        .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                    if let Some(decls) = member_node.child_node(SyntaxKind::VarDeclList) {
                        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
                            if let Some(name) = declarator.child_token(SyntaxKind::Ident) {
                                info.fields.insert(name.text().to_string(), ty.clone());
                            }
                        }
                    }
                }
                SyntaxKind::MethodDecl => {
                    let name = member_node
                        .child_token(SyntaxKind::Ident)
                        .map(|token| token.text().to_string())
                        .unwrap_or_default();
                    let return_ty = member_node
                        .child_node(SyntaxKind::TypeRef)
                        .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                    let params = self.collect_param_types(member_node);
                    info.methods
                        .entry(name.clone())
                        .or_default()
                        .push(MethodSig {
                            name,
                            return_ty,
                            params,
                        });
                }
                SyntaxKind::ConstructorDecl => {
                    let name = member_node
                        .child_token(SyntaxKind::Ident)
                        .map_or_else(String::new, |token| token.text().to_string());
                    let params = self.collect_param_types(member_node);
                    info.methods
                        .entry(name.clone())
                        .or_default()
                        .push(MethodSig {
                            name,
                            return_ty: Ty::Void,
                            params,
                        });
                }
                _ => {}
            }
        }
        info
    }

    fn collect_param_types(&self, method: &SyntaxNode) -> Vec<Ty> {
        let mut params = Vec::new();
        if let Some(list) = method.child_node(SyntaxKind::ParamList) {
            for param in list.children_nodes(SyntaxKind::Param) {
                let mut ty = param
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                if param.child_token(SyntaxKind::Ellipsis).is_some() {
                    ty = Ty::Array(Box::new(ty));
                }
                params.push(ty);
            }
        }
        params
    }
}

fn collect_type_decls(node: &SyntaxNode, out: &mut Vec<SyntaxNode>) {
    for child in node.children() {
        if let Some(child_node) = child.as_node() {
            if child_node.kind() == SyntaxKind::TypeDecl {
                out.push(child_node.clone());
            }
            collect_type_decls(child_node, out);
        }
    }
}
