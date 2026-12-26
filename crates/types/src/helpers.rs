use alloc::boxed::Box;
use alloc::string::String;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use crate::ty::Ty;

pub(crate) fn non_trivia_text(node: &SyntaxNode) -> String {
    let mut text = String::new();
    for token in node.descendant_tokens() {
        if !token.kind().is_trivia() {
            text.push_str(token.text());
        }
    }
    text
}

pub(crate) fn numeric_result(left: &Ty, right: &Ty) -> Ty {
    if left.is_unknown() {
        return right.clone();
    }
    if right.is_unknown() {
        return left.clone();
    }
    if !left.is_numeric() || !right.is_numeric() {
        return Ty::Unknown;
    }
    let rank = left
        .numeric_rank()
        .unwrap_or(0)
        .max(right.numeric_rank().unwrap_or(0));
    match rank {
        1 => Ty::Byte,
        2 => {
            if *left == Ty::Char || *right == Ty::Char {
                Ty::Int
            } else {
                Ty::Short
            }
        }
        3 => Ty::Int,
        4 => Ty::Long,
        5 => Ty::Float,
        6 => Ty::Double,
        _ => Ty::Unknown,
    }
}

pub(crate) fn string_method_return(member: &str, field: bool) -> Ty {
    if field {
        return Ty::Unknown;
    }
    match member {
        "length" | "indexOf" | "lastIndexOf" | "compareTo" | "hashCode" => Ty::Int,
        "charAt" => Ty::Char,
        "isEmpty" | "equals" | "equalsIgnoreCase" | "contains" | "startsWith" | "endsWith" => {
            Ty::Boolean
        }
        "substring" | "toUpperCase" | "toLowerCase" | "trim" | "strip" | "replace" | "concat"
        | "toString" | "repeat" | "formatted" | "valueOf" => Ty::String,
        "getBytes" => Ty::Array(Box::new(Ty::Byte)),
        "toCharArray" => Ty::Array(Box::new(Ty::Char)),
        _ => Ty::Unknown,
    }
}

pub(crate) fn is_int_literal(expression: &SyntaxNode) -> bool {
    let concrete = if expression.kind() == SyntaxKind::Expr {
        expression.first_child_node().unwrap_or(expression)
    } else {
        expression
    };
    concrete.kind() == SyntaxKind::LiteralExpr
        && concrete
            .child_node(SyntaxKind::Literal)
            .and_then(|literal| literal.first_token())
            .is_some_and(|token| token.kind() == SyntaxKind::IntLiteral)
}
