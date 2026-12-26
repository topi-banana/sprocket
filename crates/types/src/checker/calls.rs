use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::{Checker, MethodSig};
use crate::diagnostic::TypeError;
use crate::helpers::{numeric_result, string_method_return};
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn infer_field_access(&mut self, node: &SyntaxNode) -> Ty {
        let receiver_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |receiver| self.infer_expr(&receiver));
        let member = node
            .child_token(SyntaxKind::Ident)
            .map_or_else(String::new, |token| token.text().to_string());
        match &receiver_ty {
            Ty::Class(class) => self.resolve_field_type(class, &member),
            Ty::Array(_) => {
                if member == "length" {
                    Ty::Int
                } else {
                    Ty::Unknown
                }
            }
            Ty::String => string_method_return(&member, true),
            _ => Ty::Unknown,
        }
    }

    fn resolve_field_type(&self, class: &str, member: &str) -> Ty {
        let simple = class.rsplit('.').next().unwrap_or(class);
        match (simple, member) {
            ("System", "out") | ("System", "err") => Ty::Class("java.io.PrintStream".into()),
            ("System", "in") => Ty::Class("java.io.InputStream".into()),
            _ => self
                .classes
                .get(class)
                .or_else(|| self.classes.get(simple))
                .and_then(|info| info.fields.get(member).cloned())
                .unwrap_or(Ty::Unknown),
        }
    }

    pub(super) fn infer_array_access(&mut self, node: &SyntaxNode) -> Ty {
        let array_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |array| self.infer_expr(&array));
        let exprs = node.children_nodes(SyntaxKind::Expr);
        if let Some(index) = exprs.get(1) {
            let index_ty = self.infer_expr(index);
            if index_ty.is_unknown() || index_ty.is_integral() {
                // valid
            } else {
                self.diagnostics.push(TypeError::new(
                    "E0004",
                    format!(
                        "incompatible types: {} cannot be converted to int",
                        index_ty
                    ),
                    index.range(),
                ));
            }
        }
        match array_ty {
            Ty::Array(element) => *element,
            _ => Ty::Unknown,
        }
    }

    pub(super) fn infer_call(&mut self, node: &SyntaxNode) -> Ty {
        let Some(callee) = node.child_node(SyntaxKind::Expr) else {
            return Ty::Unknown;
        };
        let args = node
            .child_node(SyntaxKind::ArgList)
            .map_or_else(Vec::new, |args| {
                args.children_nodes(SyntaxKind::Expr)
                    .into_iter()
                    .map(|arg| (self.infer_expr(&arg), arg))
                    .collect::<Vec<_>>()
            });
        let callee_node = callee.first_child_node().unwrap_or(&callee);
        match callee_node.kind() {
            SyntaxKind::FieldAccessExpr => {
                let receiver_ty = callee_node
                    .child_node(SyntaxKind::Expr)
                    .map_or(Ty::Unknown, |receiver| self.infer_expr(&receiver));
                let member = callee_node
                    .child_token(SyntaxKind::Ident)
                    .map_or_else(String::new, |token| token.text().to_string());
                self.resolve_call_on_type(&receiver_ty, &member, &args, node)
            }
            SyntaxKind::NameExpr => {
                let name = callee_node
                    .child_token(SyntaxKind::Ident)
                    .map_or_else(String::new, |token| token.text().to_string());
                if let Some(class) = &self.current_class
                    && let Some(sig) = self.lookup_method(class, &name).cloned()
                {
                    self.check_call_args(&sig, &args, node);
                    return sig.return_ty;
                }
                if self.classes.contains_key(&name) {
                    return Ty::Class(name);
                }
                if name == "super" || name == "this" {
                    return self.current_class.clone().map_or(Ty::Unknown, Ty::Class);
                }
                Ty::Unknown
            }
            SyntaxKind::ThisExpr | SyntaxKind::SuperExpr => {
                self.current_class.clone().map_or(Ty::Unknown, Ty::Class)
            }
            _ => Ty::Unknown,
        }
    }

    fn resolve_call_on_type(
        &mut self,
        receiver: &Ty,
        member: &str,
        args: &[(Ty, SyntaxNode)],
        call: &SyntaxNode,
    ) -> Ty {
        match receiver {
            Ty::Class(class) => {
                let simple = class.rsplit('.').next().unwrap_or(class);
                if simple == "System" && (member == "out" || member == "err") {
                    return Ty::Class("java.io.PrintStream".into());
                }
                if simple == "PrintStream"
                    && matches!(member, "println" | "print" | "printf" | "format")
                {
                    return Ty::Void;
                }
                if simple == "Math" {
                    return match member {
                        "abs" | "max" | "min" | "round" | "floorDiv" | "floorMod" => args
                            .first()
                            .map_or(Ty::Unknown, |(ty, _)| numeric_result(ty, ty)),
                        "sqrt" | "pow" | "sin" | "cos" | "tan" | "floor" | "ceil" => Ty::Double,
                        "random" => Ty::Double,
                        _ => Ty::Unknown,
                    };
                }
                if simple == "String" {
                    return string_method_return(member, false);
                }
                if let Some(sig) = self.lookup_method(class, member).cloned() {
                    self.check_call_args(&sig, args, call);
                    return sig.return_ty;
                }
                Ty::Unknown
            }
            Ty::String => string_method_return(member, false),
            Ty::Array(_) => Ty::Unknown,
            _ => Ty::Unknown,
        }
    }

    fn check_call_args(&mut self, sig: &MethodSig, args: &[(Ty, SyntaxNode)], call: &SyntaxNode) {
        let non_varargs = sig
            .params
            .last()
            .is_some_and(|ty| matches!(ty, Ty::Array(_)));
        if !non_varargs && sig.params.len() != args.len() {
            self.diagnostics.push(TypeError::new(
                "E0005",
                format!(
                    "method `{}` expects {} arguments but {} were provided",
                    sig.name,
                    sig.params.len(),
                    args.len()
                ),
                call.range(),
            ));
            return;
        }
        for (index, (arg_ty, arg_node)) in args.iter().enumerate() {
            let Some(expected) = sig.params.get(index).or_else(|| sig.params.last()) else {
                continue;
            };
            if non_varargs && index >= sig.params.len() - 1 {
                continue;
            }
            self.check_assignable(
                expected,
                arg_ty,
                arg_node,
                "incompatible types in method invocation",
            );
        }
    }
}
