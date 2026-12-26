use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use sprocket_cst::parse as parse_cst;
use sprocket_formatter::format_source;
use sprocket_linter::{Severity, lint_source};
use sprocket_types::infer_source;

use crate::json::{Json, array, number, object, string};
use crate::server::Server;
use crate::text::{line_index, position_to_offset};

impl Server {
    pub(super) fn format_document(&self, uri: &str) -> Json {
        let Some(text) = self.documents.get(uri) else {
            return Json::Null;
        };
        let formatted = format_source(text, &self.config.formatter);
        if formatted == *text {
            return Json::Null;
        }
        let (end_line, end_character) = line_index(text, text.len());
        let edit = object([
            (
                "range",
                object([
                    (
                        "start",
                        object([("line", number(0)), ("character", number(0))]),
                    ),
                    (
                        "end",
                        object([
                            ("line", number(end_line)),
                            ("character", number(end_character)),
                        ]),
                    ),
                ]),
            ),
            ("newText", string(formatted)),
        ]);
        array(vec![edit])
    }

    pub(super) fn hover(&self, params: &Json) -> Json {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|doc| doc.get_str("uri"))
        else {
            return Json::Null;
        };
        let Some(text) = self.documents.get(uri) else {
            return Json::Null;
        };
        let line = params
            .get("position")
            .and_then(|position| position.get_u64("line"))
            .unwrap_or(0) as usize;
        let character = params
            .get("position")
            .and_then(|position| position.get_u64("character"))
            .unwrap_or(0) as usize;
        let offset = position_to_offset(text, line, character);
        let parsed = parse_cst(text);
        let token = parsed
            .root()
            .token_at_offset(offset)
            .map(|token| token.text().to_string())
            .unwrap_or_default();
        let inferred = infer_source(text);
        let Some(ty) = inferred.type_at(offset) else {
            return Json::Null;
        };
        let value = if token.is_empty() {
            format!("```java\n{}\n```", ty.display_name())
        } else {
            format!("```java\n{}: {}\n```", token, ty.display_name())
        };
        object([(
            "contents",
            object([("kind", string("markdown")), ("value", string(value))]),
        )])
    }

    pub(super) fn publish_diagnostics(&self, uri: &str) -> String {
        let Some(text) = self.documents.get(uri) else {
            return object([
                ("jsonrpc", string("2.0")),
                ("method", string("textDocument/publishDiagnostics")),
                (
                    "params",
                    object([("uri", string(uri)), ("diagnostics", array(Vec::new()))]),
                ),
            ])
            .to_json_string();
        };
        let diagnostics = lint_source(text, &self.config.linter)
            .into_iter()
            .map(|diagnostic| {
                let (start_line, start_character) =
                    line_index(text, diagnostic.range.start().min(text.len()));
                let (end_line, end_character) =
                    line_index(text, diagnostic.range.end().min(text.len()));
                let severity = match diagnostic.severity {
                    Severity::Error => 1,
                    Severity::Warning => 2,
                    Severity::Info => 3,
                };
                object([
                    (
                        "range",
                        object([
                            (
                                "start",
                                object([
                                    ("line", number(start_line)),
                                    ("character", number(start_character)),
                                ]),
                            ),
                            (
                                "end",
                                object([
                                    ("line", number(end_line)),
                                    ("character", number(end_character)),
                                ]),
                            ),
                        ]),
                    ),
                    ("severity", number(severity)),
                    ("code", string(diagnostic.rule)),
                    ("source", string("sprocket")),
                    ("message", string(diagnostic.message)),
                ])
            })
            .collect::<Vec<_>>();
        object([
            ("jsonrpc", string("2.0")),
            ("method", string("textDocument/publishDiagnostics")),
            (
                "params",
                object([("uri", string(uri)), ("diagnostics", array(diagnostics))]),
            ),
        ])
        .to_json_string()
    }
}
