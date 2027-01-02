use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use sprocket_formatter::format_source;
use sprocket_linter::{Severity, lint_analysis};
use sprocket_types::Resolution;

use crate::completions::completion_items;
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

    pub(super) fn hover(&mut self, params: &Json) -> Json {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|doc| doc.get_str("uri"))
            .map(ToString::to_string)
        else {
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
        let offset = self
            .documents
            .get(&uri)
            .map(|text| position_to_offset(text, line, character));
        let Some(offset) = offset else {
            return Json::Null;
        };
        self.ensure_analysis();
        let Some(analysis) = self.analysis.as_ref() else {
            return Json::Null;
        };
        let Some(file_id) = analysis.file_by_name(&uri) else {
            return Json::Null;
        };
        let token = analysis
            .root(file_id)
            .and_then(|root| root.token_at_offset(offset))
            .map(|token| token.text().to_string())
            .unwrap_or_default();
        let value = if let Some(symbol) = analysis.symbol_at(file_id, offset) {
            Some(symbol.signature())
        } else if let Some(occurrence) = analysis.occurrence_at(file_id, offset) {
            match &occurrence.resolution {
                Resolution::Symbol(id) => analysis
                    .symbol(*id)
                    .map(|symbol| symbol.signature())
                    .or_else(|| {
                        (!occurrence.ty.is_unknown()).then(|| occurrence.ty.display_name())
                    }),
                Resolution::External { .. } | Resolution::Builtin
                    if !occurrence.ty.is_unknown() =>
                {
                    Some(occurrence.ty.display_name())
                }
                _ => analysis
                    .semantic_type_at(file_id, offset)
                    .filter(|ty| !ty.is_unknown())
                    .map(|ty| ty.display_name()),
            }
        } else {
            analysis
                .semantic_type_at(file_id, offset)
                .filter(|ty| !ty.is_unknown())
                .map(|ty| ty.display_name())
        };
        let Some(value) = value else {
            return Json::Null;
        };
        let rendered = if token.is_empty() || value.contains(&token) {
            value
        } else {
            format!("{token}: {value}")
        };
        object([(
            "contents",
            object([
                ("kind", string("markdown")),
                ("value", string(format!("```java\n{rendered}\n```"))),
            ]),
        )])
    }

    pub(super) fn completion(&mut self, params: &Json) -> Json {
        let uri = params
            .get("textDocument")
            .and_then(|doc| doc.get_str("uri"))
            .map(ToString::to_string);
        let line = params
            .get("position")
            .and_then(|position| position.get_u64("line"))
            .unwrap_or(0) as usize;
        let character = params
            .get("position")
            .and_then(|position| position.get_u64("character"))
            .unwrap_or(0) as usize;
        let offset = uri.as_ref().and_then(|uri| {
            self.documents
                .get(uri)
                .map(|text| position_to_offset(text, line, character))
        });
        self.ensure_analysis();
        let symbols = match (uri.as_ref(), offset, self.analysis.as_ref()) {
            (Some(uri), Some(offset), Some(analysis)) => analysis
                .file_by_name(uri)
                .map(|file| analysis.visible_symbols(file, offset))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        completion_items(&symbols)
    }

    pub(super) fn publish_diagnostics(&mut self, uri: &str) -> String {
        self.ensure_analysis();
        let linter_config = self.config.linter.clone();
        let Some(analysis) = self.analysis.as_ref() else {
            return empty_diagnostics(uri);
        };
        let Some(file_id) = analysis.file_by_name(uri) else {
            return empty_diagnostics(uri);
        };
        let Some(text) = analysis.file(file_id).map(|file| file.text.as_str()) else {
            return empty_diagnostics(uri);
        };
        let diagnostics = lint_analysis(analysis, file_id, &linter_config)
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

fn empty_diagnostics(uri: &str) -> String {
    object([
        ("jsonrpc", string("2.0")),
        ("method", string("textDocument/publishDiagnostics")),
        (
            "params",
            object([("uri", string(uri)), ("diagnostics", array(Vec::new()))]),
        ),
    ])
    .to_json_string()
}
