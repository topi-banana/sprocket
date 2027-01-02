use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use sprocket_types::{Symbol, SymbolKind};

use crate::json::{Json, array, number, object, string};

pub(super) fn completion_items(symbols: &[&Symbol]) -> Json {
    let mut seen = BTreeMap::<String, ()>::new();
    let mut items = Vec::new();
    for symbol in symbols {
        if symbol.name.is_empty() || seen.insert(symbol.name.clone(), ()).is_some() {
            continue;
        }
        let kind = match symbol.kind {
            SymbolKind::Method => 2,
            SymbolKind::Constructor => 4,
            SymbolKind::Field | SymbolKind::EnumConstant => 5,
            SymbolKind::LocalVariable | SymbolKind::Parameter => 6,
            SymbolKind::Class
            | SymbolKind::Interface
            | SymbolKind::Enum
            | SymbolKind::Record
            | SymbolKind::AnnotationType
            | SymbolKind::TypeParameter => 7,
        };
        items.push(object([
            ("label", string(symbol.name.clone())),
            ("kind", number(kind)),
            ("detail", string(symbol.signature())),
        ]));
    }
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
    for keyword in keywords {
        if seen.insert(String::from(keyword), ()).is_some() {
            continue;
        }
        let kind = if keyword.starts_with(|ch: char| ch.is_uppercase()) {
            7
        } else {
            14
        };
        items.push(object([("label", string(keyword)), ("kind", number(kind))]));
    }
    object([("isIncomplete", Json::Bool(false)), ("items", array(items))])
}
