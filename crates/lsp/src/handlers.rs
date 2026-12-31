use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::json::{Json, array, number, object, string};
use crate::server::Server;

impl Server {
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
                    self.invalidate_analysis();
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
                self.invalidate_analysis();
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
                self.invalidate_analysis();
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
                self.invalidate_analysis();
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
                let result = self.completion(&params);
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
}

fn response(id: Option<Json>, result: Json) -> Vec<String> {
    let Some(id) = id else {
        return Vec::new();
    };
    let value = object([("jsonrpc", string("2.0")), ("id", id), ("result", result)]);
    vec![value.to_json_string()]
}
