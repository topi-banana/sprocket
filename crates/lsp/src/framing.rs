use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::str;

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
