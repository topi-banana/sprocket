use sprocket_lsp::{FrameDecoder, LspConfig, Server, encode_message};

#[test]
fn decodes_framed_messages_incrementally() {
    let first = encode_message("{\"a\":1}");
    let second = encode_message("{\"b\":2}");
    let mut decoder = FrameDecoder::new();
    assert!(decoder.push(&first[..5]).is_empty());
    let mut rest = first[5..].to_vec();
    rest.extend_from_slice(&second);
    let messages = decoder.push(&rest);
    assert_eq!(
        messages,
        vec!["{\"a\":1}".to_string(), "{\"b\":2}".to_string()]
    );
}

#[test]
fn handles_initialize_documents_formatting_and_shutdown() {
    let mut server = Server::new(LspConfig::default());
    let init =
        server.handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
    assert_eq!(init.len(), 1);
    assert!(init[0].contains("documentFormattingProvider"));
    let opened = server.handle_message(
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///A.java","text":"public class A { void f() { int unused = 1; } }\n"}}}"#,
    );
    assert_eq!(opened.len(), 1);
    assert!(opened[0].contains("unused-variable"));
    let formatted = server.handle_message(
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///A.java"},"options":{}}}"#,
    );
    assert_eq!(formatted.len(), 1);
    assert!(formatted[0].contains("newText"));
    let hover = server.handle_message(
        r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///A.java"},"position":{"line":0,"character":33}}}"#,
    );
    assert!(hover[0].contains("contents") || hover[0].contains("null"));
    let completion = server.handle_message(
        r#"{"jsonrpc":"2.0","id":4,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///A.java"},"position":{"line":0,"character":0}}}"#,
    );
    assert!(completion[0].contains("items"));
    let shutdown =
        server.handle_message(r#"{"jsonrpc":"2.0","id":5,"method":"shutdown","params":null}"#);
    assert!(server.is_shutdown_requested());
    assert!(shutdown[0].contains("result"));
    let _ = server.handle_message(r#"{"jsonrpc":"2.0","method":"exit"}"#);
    assert!(server.is_exit_requested());
}

#[test]
fn unknown_request_returns_json_rpc_error() {
    let mut server = Server::new(LspConfig::default());
    let response = server.handle_message(r#"{"jsonrpc":"2.0","id":9,"method":"unknown/method"}"#);
    assert_eq!(response.len(), 1);
    assert!(response[0].contains("-32601"));
}
