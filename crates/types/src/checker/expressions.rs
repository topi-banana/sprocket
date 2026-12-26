use alloc::boxed::Box;
use alloc::string::ToString;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::Checker;
use crate::helpers::numeric_result;
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn infer_expr(&mut self, expr: &SyntaxNode) -> Ty {
        let node = if expr.kind() == SyntaxKind::Expr {
            expr.first_child_node().unwrap_or(expr)
        } else {
            expr
        };
        let ty = self.infer_expr_concrete(node);
        self.expression_types.push((node.range(), ty.clone()));
        ty
    }

    fn infer_expr_concrete(&mut self, node: &SyntaxNode) -> Ty {
        match node.kind() {
            SyntaxKind::LiteralExpr => self.infer_literal(node),
            SyntaxKind::NameExpr => self.infer_name(node),
            SyntaxKind::ThisExpr => self.current_class.clone().map_or(Ty::Unknown, Ty::Class),
            SyntaxKind::SuperExpr => {
                let super_name = self
                    .current_class
                    .as_ref()
                    .and_then(|name| self.classes.get(name))
                    .and_then(|info| info.super_name.clone());
                super_name.map_or(Ty::Unknown, Ty::Class)
            }
            SyntaxKind::ParenExpr => node
                .child_node(SyntaxKind::Expr)
                .map_or(Ty::Unknown, |inner| self.infer_expr(&inner)),
            SyntaxKind::BinaryExpr => self.infer_binary(node),
            SyntaxKind::UnaryExpr => self.infer_unary(node),
            SyntaxKind::PostfixExpr => node
                .child_node(SyntaxKind::Expr)
                .map_or(Ty::Unknown, |operand| self.infer_expr(&operand)),
            SyntaxKind::AssignmentExpr => self.infer_assignment(node),
            SyntaxKind::TernaryExpr => self.infer_ternary(node),
            SyntaxKind::CastExpr => node
                .child_node(SyntaxKind::TypeRef)
                .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty)),
            SyntaxKind::InstanceofExpr => {
                if let Some(value) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&value);
                }
                Ty::Boolean
            }
            SyntaxKind::FieldAccessExpr => self.infer_field_access(node),
            SyntaxKind::ArrayAccessExpr => self.infer_array_access(node),
            SyntaxKind::CallExpr => self.infer_call(node),
            SyntaxKind::NewExpr => node
                .child_node(SyntaxKind::TypeRef)
                .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty)),
            SyntaxKind::NewArrayExpr => {
                let element = node
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                for dim in node.children_nodes(SyntaxKind::ArrayDim) {
                    if let Some(size) = dim.child_node(SyntaxKind::Expr) {
                        self.infer_expr(&size);
                    }
                }
                if let Some(init) = node.child_node(SyntaxKind::ArrayInit) {
                    self.infer_array_init(&init);
                }
                Ty::Array(Box::new(element))
            }
            SyntaxKind::ArrayInit => self.infer_array_init(node),
            SyntaxKind::LambdaExpr => self.infer_lambda(node),
            SyntaxKind::MethodRefExpr => Ty::Unknown,
            SyntaxKind::SwitchExpr => self.infer_switch_expr(node),
            _ => Ty::Unknown,
        }
    }

    fn infer_literal(&self, node: &SyntaxNode) -> Ty {
        let Some(literal) = node.child_node(SyntaxKind::Literal) else {
            return Ty::Unknown;
        };
        let Some(token) = literal.first_token() else {
            return Ty::Unknown;
        };
        match token.kind() {
            SyntaxKind::IntLiteral => Ty::Int,
            SyntaxKind::LongLiteral => Ty::Long,
            SyntaxKind::FloatLiteral => Ty::Float,
            SyntaxKind::DoubleLiteral => Ty::Double,
            SyntaxKind::CharLiteral => Ty::Char,
            SyntaxKind::StringLiteral => Ty::String,
            SyntaxKind::KwTrue | SyntaxKind::KwFalse => Ty::Boolean,
            SyntaxKind::KwNull => Ty::Null,
            _ => Ty::Unknown,
        }
    }

    fn infer_name(&self, node: &SyntaxNode) -> Ty {
        let Some(token) = node.child_token(SyntaxKind::Ident) else {
            return Ty::Unknown;
        };
        let name = token.text();
        if let Some(ty) = self.lookup_var(name) {
            return ty;
        }
        if matches!(
            name,
            "System"
                | "Math"
                | "String"
                | "Object"
                | "Integer"
                | "Long"
                | "Double"
                | "Float"
                | "Boolean"
                | "Character"
        ) {
            return Ty::Class(self.resolve_class_name(name));
        }
        if self.classes.contains_key(name) {
            return Ty::Class(name.to_string());
        }
        Ty::Unknown
    }

    fn infer_binary(&mut self, node: &SyntaxNode) -> Ty {
        let lhs = node.child_node(SyntaxKind::Expr);
        let rhs = node.children_nodes(SyntaxKind::Expr).into_iter().nth(1);
        let lhs_ty = lhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        let rhs_ty = rhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        let op = node
            .child_node(SyntaxKind::BinaryOp)
            .and_then(|op| op.first_token())
            .map(|token| token.text().to_string())
            .unwrap_or_default();
        match op.as_str() {
            "+" => {
                if lhs_ty == Ty::String || rhs_ty == Ty::String {
                    Ty::String
                } else {
                    numeric_result(&lhs_ty, &rhs_ty)
                }
            }
            "-" | "*" | "/" | "%" => numeric_result(&lhs_ty, &rhs_ty),
            "<<" | ">>" | ">>>" => {
                if lhs_ty.is_integral() || lhs_ty.is_unknown() {
                    lhs_ty
                } else {
                    Ty::Unknown
                }
            }
            "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Ty::Boolean,
            "&" | "|" | "^" => {
                if lhs_ty == Ty::Boolean || rhs_ty == Ty::Boolean {
                    Ty::Boolean
                } else {
                    numeric_result(&lhs_ty, &rhs_ty)
                }
            }
            _ => Ty::Unknown,
        }
    }

    fn infer_unary(&mut self, node: &SyntaxNode) -> Ty {
        let operand = node.child_node(SyntaxKind::Expr);
        let operand_ty = operand
            .as_ref()
            .map_or(Ty::Unknown, |operand| self.infer_expr(operand));
        let op = node
            .child_node(SyntaxKind::UnaryOp)
            .and_then(|op| op.first_token())
            .map(|token| token.text().to_string())
            .unwrap_or_default();
        match op.as_str() {
            "!" => Ty::Boolean,
            "+" | "-" | "~" => numeric_result(&operand_ty, &operand_ty),
            "++" | "--" => operand_ty,
            _ => operand_ty,
        }
    }

    fn infer_assignment(&mut self, node: &SyntaxNode) -> Ty {
        let exprs = node.children_nodes(SyntaxKind::Expr);
        let lhs = exprs.first();
        let rhs = exprs.get(1);
        let lhs_ty = lhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        let rhs_ty = rhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        if let Some(rhs_expr) = rhs {
            self.check_assignable(
                &lhs_ty,
                &rhs_ty,
                rhs_expr,
                "incompatible types in assignment",
            );
        }
        lhs_ty
    }

    fn infer_ternary(&mut self, node: &SyntaxNode) -> Ty {
        let exprs = node.children_nodes(SyntaxKind::Expr);
        if let Some(cond) = exprs.first() {
            self.check_condition(cond);
        }
        let then_ty = exprs
            .get(1)
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
        let else_ty = exprs
            .get(2)
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
        if then_ty == else_ty {
            return then_ty;
        }
        if then_ty == Ty::Null && else_ty.is_reference() {
            return else_ty;
        }
        if else_ty == Ty::Null && then_ty.is_reference() {
            return then_ty;
        }
        if then_ty.is_numeric() && else_ty.is_numeric() {
            return numeric_result(&then_ty, &else_ty);
        }
        if then_ty.is_unknown() {
            return else_ty;
        }
        if else_ty.is_unknown() {
            return then_ty;
        }
        Ty::Unknown
    }
}
