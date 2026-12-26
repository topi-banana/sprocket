use alloc::vec::Vec;

use crate::json::{Json, array, number, object, string};

pub(super) fn completion_items() -> Json {
    let keywords = [
        "class",
        "interface",
        "enum",
        "record",
        "public",
        "private",
        "protected",
        "static",
        "final",
        "abstract",
        "void",
        "int",
        "long",
        "double",
        "boolean",
        "char",
        "String",
        "return",
        "if",
        "else",
        "for",
        "while",
        "switch",
        "case",
        "default",
        "new",
        "try",
        "catch",
        "finally",
        "throw",
        "throws",
        "import",
        "package",
        "extends",
        "implements",
        "true",
        "false",
        "null",
        "this",
        "super",
        "System",
        "Math",
    ];
    let items = keywords
        .iter()
        .map(|keyword| {
            let kind = if keyword.starts_with(|ch: char| ch.is_uppercase()) {
                7
            } else {
                14
            };
            object([("label", string(*keyword)), ("kind", number(kind))])
        })
        .collect::<Vec<_>>();
    object([("isIncomplete", Json::Bool(false)), ("items", array(items))])
}
