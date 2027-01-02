use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, SyntaxToken};
use sprocket_types::{Analysis, FileId, Occurrence, Resolution, Symbol, SymbolKind, Ty};

use crate::config::{LintLevel, Nullability, NullabilityRule};
use crate::diagnostic::{LintDiagnostic, Severity};

/// Enforce `@Nullable`/`@NonNull` declarations and reject method calls on
/// values whose nullability is known to be nullable.
pub(crate) fn check_nullability(
    analysis: &Analysis,
    file: FileId,
    rule: NullabilityRule,
    level: LintLevel,
    diagnostics: &mut Vec<LintDiagnostic>,
) {
    if !level.is_enabled() {
        return;
    }
    let severity = level.severity();
    check_declarations(analysis, file, rule, severity, diagnostics);
    check_dereferences(analysis, file, rule, severity, diagnostics);
}

fn check_declarations(
    analysis: &Analysis,
    file: FileId,
    rule: NullabilityRule,
    severity: Severity,
    diagnostics: &mut Vec<LintDiagnostic>,
) {
    for symbol in analysis.symbols_in_file(file) {
        if !requires_nullability(symbol) {
            continue;
        }
        let nullable = symbol.has_annotation("Nullable");
        let non_null = symbol.has_annotation("NonNull");
        let range = symbol.type_range.unwrap_or(symbol.name_range);
        if nullable && non_null {
            diagnostics.push(LintDiagnostic::new(
                "nullability",
                format!(
                    "conflicting nullability annotations on {} `{}`",
                    symbol_description(symbol.kind),
                    symbol.name
                ),
                range,
                severity,
            ));
            continue;
        }
        if nullable || non_null {
            continue;
        }
        if matches!(rule, NullabilityRule::Enforce) {
            diagnostics.push(LintDiagnostic::new(
                "nullability",
                format!(
                    "missing nullability annotation on {} `{}`: add `@Nullable` or `@NonNull`",
                    symbol_description(symbol.kind),
                    symbol.name
                ),
                range,
                severity,
            ));
        }
    }
}

fn check_dereferences(
    analysis: &Analysis,
    file: FileId,
    rule: NullabilityRule,
    severity: Severity,
    diagnostics: &mut Vec<LintDiagnostic>,
) {
    let Some(root) = analysis.root(file) else {
        return;
    };
    for node in root.descendants() {
        if node.kind() != SyntaxKind::CallExpr {
            continue;
        }
        let Some(callee) = node.child_node(SyntaxKind::Expr) else {
            continue;
        };
        let callee_node = concrete_expr(&callee);
        if callee_node.kind() != SyntaxKind::FieldAccessExpr {
            continue;
        }
        let Some(receiver) = callee_node.child_node(SyntaxKind::Expr) else {
            continue;
        };
        let Some(member) = callee_node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let Some(receiver_ty) = expression_type(analysis, file, &receiver) else {
            continue;
        };
        if !is_reference_value_ty(receiver_ty) {
            continue;
        }
        if receiver_nullability(analysis, file, &receiver, rule) != Nullability::Nullable {
            continue;
        }
        diagnostics.push(LintDiagnostic::new(
            "nullability",
            format!("cannot call method `{}` on a nullable value", member.text()),
            receiver.range(),
            severity,
        ));
    }
}

fn requires_nullability(symbol: &Symbol) -> bool {
    match symbol.kind {
        SymbolKind::Field
        | SymbolKind::LocalVariable
        | SymbolKind::Parameter
        | SymbolKind::Method => is_declared_reference_ty(&symbol.ty),
        _ => false,
    }
}

fn is_declared_reference_ty(ty: &Ty) -> bool {
    matches!(ty, Ty::String | Ty::Class(_) | Ty::Array(_))
}

fn is_reference_value_ty(ty: &Ty) -> bool {
    matches!(ty, Ty::String | Ty::Class(_) | Ty::Array(_) | Ty::Null)
}

fn symbol_description(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Field => "field",
        SymbolKind::LocalVariable => "local variable",
        SymbolKind::Parameter => "parameter",
        SymbolKind::Method => "method return type",
        _ => "declaration",
    }
}

fn concrete_expr(node: &SyntaxNode) -> &SyntaxNode {
    if node.kind() == SyntaxKind::Expr {
        node.first_child_node().unwrap_or(node)
    } else {
        node
    }
}

fn expression_type<'a>(analysis: &'a Analysis, file: FileId, expr: &SyntaxNode) -> Option<&'a Ty> {
    let node = concrete_expr(expr);
    let range = node.range();
    analysis
        .expression_types_in_file(file)
        .find(|entry| entry.range == range)
        .map(|entry| &entry.ty)
        .or_else(|| {
            if range.is_empty() {
                analysis.type_at(file, range.start())
            } else {
                analysis
                    .type_at(file, range.start())
                    .or_else(|| analysis.type_at(file, range.end().saturating_sub(1)))
            }
        })
}

fn fallback(rule: NullabilityRule) -> Nullability {
    match rule {
        NullabilityRule::Default(nullability) => nullability,
        // Missing annotations are already reported by the declaration check;
        // avoid cascading dereference errors in enforce mode.
        NullabilityRule::Enforce => Nullability::NonNull,
    }
}

fn symbol_nullability(symbol: &Symbol, rule: NullabilityRule) -> Nullability {
    let nullable = symbol.has_annotation("Nullable");
    let non_null = symbol.has_annotation("NonNull");
    match (nullable, non_null) {
        (true, false) => Nullability::Nullable,
        (false, true) => Nullability::NonNull,
        // Conflicting annotations are reported separately; stay conservative.
        (true, true) => Nullability::Nullable,
        (false, false) => fallback(rule),
    }
}

fn receiver_nullability(
    analysis: &Analysis,
    file: FileId,
    expr: &SyntaxNode,
    rule: NullabilityRule,
) -> Nullability {
    let node = concrete_expr(expr);
    match node.kind() {
        SyntaxKind::NameExpr => name_nullability(analysis, file, node, rule),
        SyntaxKind::FieldAccessExpr => {
            let Some(member) = node.child_token(SyntaxKind::Ident) else {
                return fallback(rule);
            };
            occurrence_symbol(analysis, file, member.range().start())
                .map_or_else(|| fallback(rule), |symbol| symbol_nullability(symbol, rule))
        }
        SyntaxKind::CallExpr => call_nullability(analysis, file, node, rule),
        SyntaxKind::NewExpr
        | SyntaxKind::NewArrayExpr
        | SyntaxKind::ThisExpr
        | SyntaxKind::SuperExpr
        | SyntaxKind::ArrayInit
        | SyntaxKind::LambdaExpr
        | SyntaxKind::MethodRefExpr
        | SyntaxKind::ClassLiteralExpr => Nullability::NonNull,
        SyntaxKind::LiteralExpr => {
            if contains_null_literal(node) {
                Nullability::Nullable
            } else {
                Nullability::NonNull
            }
        }
        SyntaxKind::ParenExpr => node.child_node(SyntaxKind::Expr).map_or_else(
            || fallback(rule),
            |inner| receiver_nullability(analysis, file, &inner, rule),
        ),
        SyntaxKind::CastExpr => cast_nullability(analysis, file, node, rule),
        SyntaxKind::TernaryExpr => ternary_nullability(analysis, file, node, rule),
        SyntaxKind::AssignmentExpr => {
            let exprs = node.children_nodes(SyntaxKind::Expr);
            exprs.get(1).map_or_else(
                || fallback(rule),
                |rhs| receiver_nullability(analysis, file, rhs, rule),
            )
        }
        SyntaxKind::UnaryExpr | SyntaxKind::PostfixExpr => {
            node.child_node(SyntaxKind::Expr).map_or_else(
                || fallback(rule),
                |operand| receiver_nullability(analysis, file, &operand, rule),
            )
        }
        SyntaxKind::BinaryExpr => {
            if expression_type(analysis, file, node).is_some_and(|ty| matches!(ty, Ty::String)) {
                Nullability::NonNull
            } else {
                fallback(rule)
            }
        }
        _ => fallback(rule),
    }
}

fn name_nullability(
    analysis: &Analysis,
    file: FileId,
    node: &SyntaxNode,
    rule: NullabilityRule,
) -> Nullability {
    let Some(token) = node.child_token(SyntaxKind::Ident) else {
        return fallback(rule);
    };
    let Some(occurrence) = analysis.occurrence_at(file, token.range().start()) else {
        return fallback(rule);
    };
    match &occurrence.resolution {
        Resolution::Symbol(id) => analysis.symbol(*id).map_or_else(
            || fallback(rule),
            |symbol| {
                if symbol.kind.is_type() {
                    Nullability::NonNull
                } else {
                    symbol_nullability(symbol, rule)
                }
            },
        ),
        Resolution::External { .. } if is_type_name_receiver(&token, occurrence) => {
            Nullability::NonNull
        }
        _ => fallback(rule),
    }
}

fn is_type_name_receiver(token: &SyntaxToken, occurrence: &Occurrence) -> bool {
    let Some(internal) = occurrence.ty.internal_name() else {
        return false;
    };
    let simple = internal.rsplit(['/', '$']).next().unwrap_or(internal);
    token.text() == simple
}

fn call_nullability(
    analysis: &Analysis,
    file: FileId,
    node: &SyntaxNode,
    rule: NullabilityRule,
) -> Nullability {
    let Some(callee) = node.child_node(SyntaxKind::Expr) else {
        return fallback(rule);
    };
    let callee_node = concrete_expr(&callee);
    let token = match callee_node.kind() {
        SyntaxKind::FieldAccessExpr | SyntaxKind::NameExpr => {
            callee_node.child_token(SyntaxKind::Ident)
        }
        SyntaxKind::ThisExpr | SyntaxKind::SuperExpr => return Nullability::NonNull,
        _ => None,
    };
    let Some(token) = token else {
        return fallback(rule);
    };
    occurrence_symbol(analysis, file, token.range().start())
        .map_or_else(|| fallback(rule), |symbol| symbol_nullability(symbol, rule))
}

fn occurrence_symbol(analysis: &Analysis, file: FileId, offset: usize) -> Option<&Symbol> {
    let occurrence = analysis.occurrence_at(file, offset)?;
    match occurrence.resolution {
        Resolution::Symbol(id) => analysis.symbol(id),
        _ => None,
    }
}

fn cast_nullability(
    analysis: &Analysis,
    file: FileId,
    node: &SyntaxNode,
    rule: NullabilityRule,
) -> Nullability {
    if let Some(type_ref) = node.child_node(SyntaxKind::TypeRef) {
        let mut nullable = false;
        let mut non_null = false;
        for child in type_ref.children() {
            let Some(child) = child.as_node() else {
                continue;
            };
            if child.kind() != SyntaxKind::Annotation {
                continue;
            }
            if let Some(name) = annotation_simple_name(child) {
                if name == "Nullable" {
                    nullable = true;
                } else if name == "NonNull" {
                    non_null = true;
                }
            }
        }
        if nullable && !non_null {
            return Nullability::Nullable;
        }
        if non_null && !nullable {
            return Nullability::NonNull;
        }
    }
    node.child_node(SyntaxKind::Expr).map_or_else(
        || fallback(rule),
        |operand| receiver_nullability(analysis, file, &operand, rule),
    )
}

fn annotation_simple_name(annotation: &SyntaxNode) -> Option<String> {
    let name = annotation.child_node(SyntaxKind::QualifiedName)?;
    let mut text = String::new();
    for token in name.descendant_tokens() {
        if !token.kind().is_trivia() {
            text.push_str(token.text());
        }
    }
    if text.is_empty() {
        return None;
    }
    let simple = text.rsplit('.').next().unwrap_or(&text);
    Some(String::from(simple))
}

fn ternary_nullability(
    analysis: &Analysis,
    file: FileId,
    node: &SyntaxNode,
    rule: NullabilityRule,
) -> Nullability {
    let exprs = node.children_nodes(SyntaxKind::Expr);
    let then_n = exprs
        .get(1)
        .map(|expr| receiver_nullability(analysis, file, expr, rule));
    let else_n = exprs
        .get(2)
        .map(|expr| receiver_nullability(analysis, file, expr, rule));
    match (then_n, else_n) {
        (Some(Nullability::Nullable), _) | (_, Some(Nullability::Nullable)) => {
            Nullability::Nullable
        }
        (Some(Nullability::NonNull), Some(Nullability::NonNull)) => Nullability::NonNull,
        _ => fallback(rule),
    }
}

fn contains_null_literal(node: &SyntaxNode) -> bool {
    node.descendant_tokens()
        .any(|token| token.kind() == SyntaxKind::KwNull)
}
