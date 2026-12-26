use alloc::boxed::Box;
use alloc::string::ToString;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::Checker;
use crate::helpers::numeric_result;
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn infer_array_init(&mut self, node: &SyntaxNode) -> Ty {
        let mut element_ty: Option<Ty> = None;
        if let Some(list) = node.child_node(SyntaxKind::ArrayInitList) {
            for element in list.children_nodes(SyntaxKind::ArrayInitElement) {
                if let Some(inner) = element.first_child_node() {
                    let ty = if inner.kind() == SyntaxKind::Expr {
                        self.infer_expr(inner)
                    } else if inner.kind() == SyntaxKind::ArrayInit {
                        self.infer_array_init(inner)
                    } else {
                        Ty::Unknown
                    };
                    if element_ty
                        .as_ref()
                        .is_none_or(|existing| existing == &Ty::Unknown)
                    {
                        element_ty = Some(ty);
                    }
                }
            }
        }
        Ty::Array(Box::new(element_ty.unwrap_or(Ty::Unknown)))
    }

    pub(super) fn infer_lambda(&mut self, node: &SyntaxNode) -> Ty {
        self.push_scope();
        if let Some(params) = node.child_node(SyntaxKind::LambdaParams) {
            for param in params.children_nodes(SyntaxKind::Param) {
                self.declare_param(&param);
            }
            if let Some(name) = params.child_token(SyntaxKind::Ident) {
                self.declare(name.text().to_string(), Ty::Unknown);
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::LambdaBody) {
            if let Some(block) = body.child_node(SyntaxKind::Block) {
                self.check_block(&block);
            } else if let Some(expr) = body.child_node(SyntaxKind::Expr) {
                self.infer_expr(&expr);
            }
        }
        self.pop_scope();
        Ty::Unknown
    }

    pub(super) fn infer_switch_expr(&mut self, node: &SyntaxNode) -> Ty {
        if let Some(selector) = node.child_node(SyntaxKind::Expr) {
            self.infer_expr(&selector);
        }
        let mut result = Ty::Unknown;
        for case in node.children_nodes(SyntaxKind::SwitchExprCase) {
            if let Some(expr) = case.child_node(SyntaxKind::Expr) {
                let ty = self.infer_expr(&expr);
                if result == Ty::Unknown {
                    result = ty;
                } else if result != ty && result != Ty::Unknown {
                    if result.is_numeric() && ty.is_numeric() {
                        result = numeric_result(&result, &ty);
                    } else {
                        result = Ty::Unknown;
                    }
                }
            }
        }
        result
    }
}
