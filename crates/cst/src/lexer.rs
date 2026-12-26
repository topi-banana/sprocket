use alloc::vec::Vec;

use crate::SyntaxKind;

mod literals;
mod punctuation;

use literals::{scan_char, scan_number, scan_string};
use punctuation::scan_punct;

/// A lexed token with a byte range into the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LexToken {
    pub kind: SyntaxKind,
    pub start: usize,
    pub end: usize,
}

/// Tokenize Java source into a lossless stream including trivia.
#[must_use]
pub fn lex(src: &str) -> Vec<LexToken> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let len = src.len();
    let mut pos = 0;
    while pos < len {
        let ch = src[pos..].chars().next().unwrap_or('\0');
        let start = pos;
        if ch.is_whitespace() {
            pos += ch.len_utf8();
            while pos < len {
                let next = src[pos..].chars().next().unwrap_or('\0');
                if !next.is_whitespace() {
                    break;
                }
                pos += next.len_utf8();
            }
            tokens.push(token(SyntaxKind::Whitespace, start, pos));
            continue;
        }
        if bytes[pos..].starts_with(b"//") {
            pos += 2;
            while pos < len && bytes[pos] != b'\n' && bytes[pos] != b'\r' {
                pos += 1;
            }
            tokens.push(token(SyntaxKind::LineComment, start, pos));
            continue;
        }
        if bytes[pos..].starts_with(b"/*") {
            pos += 2;
            while pos + 1 < len && !bytes[pos..].starts_with(b"*/") {
                pos += 1;
            }
            if pos + 1 < len {
                pos += 2;
            } else {
                pos = len;
            }
            tokens.push(token(SyntaxKind::BlockComment, start, pos));
            continue;
        }
        if ch == '"' {
            let triple = bytes[pos..].starts_with(b"\"\"\"");
            let kind = scan_string(src, &mut pos, triple);
            tokens.push(token(kind, start, pos));
            continue;
        }
        if ch == '\'' {
            let kind = scan_char(src, &mut pos);
            tokens.push(token(kind, start, pos));
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == '.' && pos + 1 < len && src.as_bytes()[pos + 1].is_ascii_digit())
        {
            let kind = scan_number(src, &mut pos);
            tokens.push(token(kind, start, pos));
            continue;
        }
        if is_ident_start(ch) {
            pos += ch.len_utf8();
            while pos < len {
                let next = src[pos..].chars().next().unwrap_or('\0');
                if !is_ident_continue(next) {
                    break;
                }
                pos += next.len_utf8();
            }
            let text = &src[start..pos];
            let kind = SyntaxKind::from_keyword(text).unwrap_or(SyntaxKind::Ident);
            tokens.push(token(kind, start, pos));
            continue;
        }
        if let Some((kind, len)) = scan_punct(&src[pos..]) {
            pos += len;
            tokens.push(token(kind, start, pos));
            continue;
        }
        pos += ch.len_utf8();
        tokens.push(token(SyntaxKind::Invalid, start, pos));
    }
    tokens
}

fn token(kind: SyntaxKind, start: usize, end: usize) -> LexToken {
    LexToken { kind, start, end }
}

fn is_ident_start(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_alphanumeric()
}
