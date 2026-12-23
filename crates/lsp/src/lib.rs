//! Minimal `no_std` Language Server Protocol implementation.
//!
//! The crate implements JSON-RPC framing, document synchronization, publish
//! diagnostics (syntax, lint, and type errors), document formatting, hover,
//! and keyword completion. Transport I/O is intentionally left to the CLI so
//! this crate remains `no_std`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod json;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::str;

use sprocket_cst::parse as parse_cst;
use sprocket_formatter::{FormatterConfig, format_source};
use sprocket_linter::{LinterConfig, Severity, lint_source};
use sprocket_types::infer_source;

use json::{Json, array, number, object, string};

/// Configuration for the language server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspConfig {
    pub formatter: FormatterConfig,
    pub linter: LinterConfig,
}

/// Minimal JSON-RPC/LSP server state.
#[derive(Debug, Default)]
pub struct Server {
    documents: BTreeMap<String, String>,
    config: LspConfig,
    shutdown_requested: bool,
    exit_requested: bool,
}

impl Server {
    #[must_use]
    pub fn new(config: LspConfig) -> Self {
        Self {
            documents: BTreeMap::new(),
            config,
            shutdown_requested: false,
            exit_requested: false,
        }
    }

    #[must_use]
    pub const fn is_shutdown_requested(&self) -> bool {
        self.shutdown_requested
    }

    #[must_use]
    pub const fn is_exit_requested(&self) -> bool {
        self.exit_requested
    }

    #[must_use]
    pub fn document(&self, uri: &str) -> Option<&str> {
        self.documents.get(uri).map(String::as_str)
    }

    /// Handle one JSON-RPC message payload (without LSP headers) and return
    /// zero or more JSON-RPC payloads to send back.
    #[must_use]
    pub fn handle_message(&mut self, payload: &str) -> Vec<String> {
        let Some(value) = Json::parse(payload) else {
            return vec![
                object([
                    ("jsonrpc", string("2.0")),
                    ("id", Json::Null),
                    (
                        "error",
                        object([
                            ("code", Json::Number("-32700".into())),
                            ("message", string("parse error")),
                        ]),
                    ),
                ])
                .to_json_string(),
            ];
        };
        let Some(method) = value.get_str("method").map(ToString::to_string) else {
            return Vec::new();
        };
        let id = value.get("id").cloned();
        let params = value.get("params").cloned().unwrap_or(Json::Null);
        match method.as_str() {
            "initialize" => {
                let result = object([
                    (
                        "capabilities",
                        object([
                            (
                                "textDocumentSync",
                                object([("openClose", Json::Bool(true)), ("change", number(1))]),
                            ),
                            ("documentFormattingProvider", Json::Bool(true)),
                            ("hoverProvider", Json::Bool(true)),
                            (
                                "completionProvider",
                                object([("triggerCharacters", array(vec![string(".")]))]),
                            ),
                        ]),
                    ),
                    (
                        "serverInfo",
                        object([
                            ("name", string("sprocket")),
                            ("version", string(env!("CARGO_PKG_VERSION"))),
                        ]),
                    ),
                ]);
                response(id, result)
            }
            "initialized" => Vec::new(),
            "shutdown" => {
                self.shutdown_requested = true;
                response(id, Json::Null)
            }
            "exit" => {
                self.exit_requested = true;
                Vec::new()
            }
            "textDocument/didOpen" => {
                if let Some(document) = params.get("textDocument") {
                    let uri = document.get_str("uri").unwrap_or_default().to_string();
                    let text = document.get_str("text").unwrap_or_default().to_string();
                    self.documents.insert(uri.clone(), text);
                    vec![self.publish_diagnostics(&uri)]
                } else {
                    Vec::new()
                }
            }
            "textDocument/didChange" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|doc| doc.get_str("uri"))
                    .unwrap_or_default()
                    .to_string();
                if let Some(changes) = params.get("contentChanges").and_then(Json::as_array)
                    && let Some(change) = changes.last()
                    && let Some(text) = change.get_str("text")
                {
                    self.documents.insert(uri.clone(), text.to_string());
                }
                if self.documents.contains_key(&uri) {
                    vec![self.publish_diagnostics(&uri)]
                } else {
                    Vec::new()
                }
            }
            "textDocument/didSave" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|doc| doc.get_str("uri"))
                    .unwrap_or_default()
                    .to_string();
                if let Some(text) = params.get_str("text") {
                    self.documents.insert(uri.clone(), text.to_string());
                }
                if self.documents.contains_key(&uri) {
                    vec![self.publish_diagnostics(&uri)]
                } else {
                    Vec::new()
                }
            }
            "textDocument/didClose" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|doc| doc.get_str("uri"))
                    .unwrap_or_default()
                    .to_string();
                self.documents.remove(&uri);
                let notification = object([
                    ("jsonrpc", string("2.0")),
                    ("method", string("textDocument/publishDiagnostics")),
                    (
                        "params",
                        object([("uri", string(uri)), ("diagnostics", array(Vec::new()))]),
                    ),
                ]);
                vec![notification.to_json_string()]
            }
            "textDocument/formatting" => {
                let uri = params
                    .get("textDocument")
                    .and_then(|doc| doc.get_str("uri"))
                    .unwrap_or_default()
                    .to_string();
                let result = self.format_document(&uri);
                response(id, result)
            }
            "textDocument/hover" => {
                let result = self.hover(&params);
                response(id, result)
            }
            "textDocument/completion" => {
                let result = completion_items();
                response(id, result)
            }
            _ => {
                if let Some(id) = id {
                    let response = object([
                        ("jsonrpc", string("2.0")),
                        ("id", id),
                        (
                            "error",
                            object([
                                ("code", Json::Number("-32601".into())),
                                ("message", string(format!("method not found: {method}"))),
                            ]),
                        ),
                    ]);
                    vec![response.to_json_string()]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn format_document(&self, uri: &str) -> Json {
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

    fn hover(&self, params: &Json) -> Json {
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

    fn publish_diagnostics(&self, uri: &str) -> String {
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

fn response(id: Option<Json>, result: Json) -> Vec<String> {
    let Some(id) = id else {
        return Vec::new();
    };
    let value = object([("jsonrpc", string("2.0")), ("id", id), ("result", result)]);
    vec![value.to_json_string()]
}

fn completion_items() -> Json {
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

fn line_index(text: &str, offset: usize) -> (usize, usize) {
    let mut line = 0usize;
    let mut character = 0usize;
    for (index, ch) in text.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            character = 0;
        } else if ch != '\r' {
            character += ch.len_utf16();
        }
    }
    (line, character)
}

fn position_to_offset(text: &str, target_line: usize, target_character: usize) -> usize {
    let mut line = 0usize;
    let mut character = 0usize;
    for (index, ch) in text.char_indices() {
        if line == target_line && character >= target_character {
            return index;
        }
        if ch == '\n' {
            if line == target_line {
                return index;
            }
            line += 1;
            character = 0;
        } else if ch != '\r' {
            character += ch.len_utf16();
        }
    }
    text.len()
}

/// Encode one payload with an LSP `Content-Length` header.
#[must_use]
pub fn encode_message(payload: &str) -> Vec<u8> {
    let mut message = format!("Content-Length: {}\r\n\r\n", payload.len()).into_bytes();
    message.extend_from_slice(payload.as_bytes());
    message
}

/// Incremental decoder for LSP `Content-Length` framed messages.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
}

impl FrameDecoder {
    #[must_use]
    pub fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    /// Feed bytes and return all complete JSON payloads.
    #[must_use]
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut messages = Vec::new();
        while let Some(header_end) = find_header_end(&self.buffer) {
            let Ok(header_text) = str::from_utf8(&self.buffer[..header_end]) else {
                self.buffer.clear();
                break;
            };
            let Some(length) = parse_content_length(header_text) else {
                self.buffer.clear();
                break;
            };
            let body_start = header_end + 4;
            if self.buffer.len() < body_start + length {
                break;
            }
            let body = &self.buffer[body_start..body_start + length];
            if let Ok(message) = str::from_utf8(body) {
                messages.push(message.to_string());
            }
            self.buffer.drain(..body_start + length);
        }
        messages
    }
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn parse_content_length(headers: &str) -> Option<usize> {
    for line in headers.split("\r\n") {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            return value.trim().parse().ok();
        }
    }
    None
}
