use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};

use sprocket_cst::{SyntaxKind, SyntaxNode};

use super::Checker;
use crate::diagnostic::TypeError;
use crate::helpers::{is_int_literal, non_trivia_text};
use crate::ty::Ty;

impl Checker<'_> {
    pub(super) fn resolve_class_name(&self, name: &str) -> String {
        if name.contains('.') {
            return name.to_string();
        }
        if let Some(imported) = self.imports.get(name) {
            return imported.clone();
        }
        if matches!(
            name,
            "String" | "Object" | "Integer" | "Long" | "Double" | "Float" | "Boolean" | "Character"
        ) {
            return format!("java.lang.{name}");
        }
        if self.classes.contains_key(name) {
            return name.to_string();
        }
        for prefix in &self.wildcard_imports {
            if prefix.starts_with("java.lang") {
                return format!("{prefix}.{name}");
            }
        }
        name.to_string()
    }

    pub(super) fn resolve_type_ref_node(&self, type_ref: &SyntaxNode) -> Ty {
        let node = if type_ref.kind() == SyntaxKind::TypeRef {
            type_ref.first_child_node().unwrap_or(type_ref)
        } else {
            type_ref
        };
        match node.kind() {
            SyntaxKind::PrimitiveType => {
                let text = node
                    .first_token()
                    .map_or_else(String::new, |token| token.text().to_string());
                match text.as_str() {
                    "byte" => Ty::Byte,
                    "short" => Ty::Short,
                    "char" => Ty::Char,
                    "int" => Ty::Int,
                    "long" => Ty::Long,
                    "float" => Ty::Float,
                    "double" => Ty::Double,
                    "boolean" => Ty::Boolean,
                    _ => Ty::Unknown,
                }
            }
            SyntaxKind::VoidType => Ty::Void,
            SyntaxKind::NamedType => {
                let name = node
                    .child_node(SyntaxKind::QualifiedName)
                    .map_or_else(String::new, |name| non_trivia_text(&name));
                if name == "String" || name == "java.lang.String" {
                    Ty::String
                } else if name == "var" {
                    Ty::Unknown
                } else {
                    Ty::Class(self.resolve_class_name(&name))
                }
            }
            SyntaxKind::ArrayType => {
                let element = node
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |element| self.resolve_type_ref_node(&element));
                Ty::Array(Box::new(element))
            }
            _ => Ty::Unknown,
        }
    }

    fn is_subclass(&self, child: &str, parent: &str) -> bool {
        if parent == "java.lang.Object" || parent == "Object" {
            return child != "java.lang.Object" && child != "Object" || child == parent;
        }
        if child == parent {
            return true;
        }
        let mut current = Some(child.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                return false;
            }
            let Some(info) = self.classes.get(&name) else {
                return false;
            };
            let Some(super_name) = &info.super_name else {
                return false;
            };
            if super_name == parent || super_name.rsplit('.').next() == parent.rsplit('.').next() {
                return true;
            }
            current = Some(super_name.clone());
        }
        false
    }

    pub(super) fn check_assignable(
        &mut self,
        expected: &Ty,
        found: &Ty,
        expression: &SyntaxNode,
        context: &str,
    ) {
        if self.is_assignable(expected, found, expression) {
            return;
        }
        self.diagnostics.push(TypeError::new(
            "E0006",
            format!(
                "{context}: {} cannot be converted to {}",
                found.display_name(),
                expected.display_name()
            ),
            expression.range(),
        ));
    }

    fn is_assignable(&self, expected: &Ty, found: &Ty, expression: &SyntaxNode) -> bool {
        if expected.is_unknown() || found.is_unknown() {
            return true;
        }
        if expected == found {
            return true;
        }
        if *found == Ty::Null && expected.is_reference() && *expected != Ty::Null {
            return true;
        }
        if expected.is_numeric()
            && found.is_numeric()
            && let Some(expected_rank) = expected.numeric_rank()
            && let Some(found_rank) = found.numeric_rank()
        {
            if found_rank <= expected_rank {
                return true;
            }
            // An int literal may be assigned to byte/short/char.
            if *found == Ty::Int
                && matches!(expected, Ty::Byte | Ty::Short | Ty::Char)
                && is_int_literal(expression)
            {
                return true;
            }
        }
        // Primitive boxing/unboxing.
        if let (Ty::Class(name), primitive) = (expected, found)
            && matches!(
                (name.rsplit('.').next().unwrap_or(name), primitive),
                ("Integer", Ty::Int)
                    | ("Long", Ty::Long)
                    | ("Double", Ty::Double)
                    | ("Float", Ty::Float)
                    | ("Boolean", Ty::Boolean)
                    | ("Character", Ty::Char)
            )
        {
            return true;
        }
        if let (primitive, Ty::Class(name)) = (expected, found)
            && matches!(
                (name.rsplit('.').next().unwrap_or(name), primitive),
                ("Integer", Ty::Int)
                    | ("Long", Ty::Long)
                    | ("Double", Ty::Double)
                    | ("Float", Ty::Float)
                    | ("Boolean", Ty::Boolean)
                    | ("Character", Ty::Char)
            )
        {
            return true;
        }
        match (expected, found) {
            (Ty::String, Ty::String) => true,
            (Ty::Class(expected), Ty::Class(found)) => {
                let found_simple = found.rsplit('.').next().unwrap_or(found);
                let expected_simple = expected.rsplit('.').next().unwrap_or(expected);
                self.is_subclass(found_simple, expected_simple) || self.is_subclass(found, expected)
            }
            (Ty::Class(expected), Ty::String) => matches!(
                expected.rsplit('.').next().unwrap_or(expected),
                "Object" | "String" | "CharSequence" | "Comparable" | "Serializable"
            ),
            (Ty::Class(expected), Ty::Array(_)) => matches!(
                expected.rsplit('.').next().unwrap_or(expected),
                "Object" | "Cloneable" | "Serializable"
            ),
            (Ty::Array(expected), Ty::Array(found)) => {
                self.is_assignable(expected, found, expression)
            }
            _ => false,
        }
    }
}
