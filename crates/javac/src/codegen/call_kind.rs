use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallKind {
    Static,
    Virtual,
    Special,
}

pub(crate) fn external_is_interface(name: &str) -> bool {
    let simple = name.rsplit('/').next().unwrap_or(name);
    matches!(
        simple,
        "Iterable"
            | "Collection"
            | "List"
            | "Set"
            | "SortedSet"
            | "NavigableSet"
            | "Queue"
            | "Deque"
            | "Map"
            | "Iterator"
            | "CharSequence"
            | "Runnable"
            | "Comparable"
            | "AutoCloseable"
            | "Closeable"
            | "Function"
            | "IntUnaryOperator"
            | "Consumer"
            | "Supplier"
            | "Predicate"
    )
}

pub(crate) fn constructor_call(statement: &Stmt) -> Option<(bool, &[Expr], Option<&Expr>)> {
    let Stmt::Expr {
        expr: Expr::Call { callee, args, .. },
        ..
    } = statement
    else {
        return None;
    };
    match callee.as_ref() {
        Expr::Super(_) => Some((false, args, None)),
        Expr::This(_) => Some((true, args, None)),
        Expr::SuperQualifier(qualifier, _) => Some((false, args, Some(qualifier.as_ref()))),
        _ => None,
    }
}
