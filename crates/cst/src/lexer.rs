use alloc::vec::Vec;

use crate::SyntaxKind;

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

fn scan_string(src: &str, pos: &mut usize, triple: bool) -> SyntaxKind {
    let bytes = src.as_bytes();
    let len = src.len();
    if triple {
        *pos += 3;
        while *pos < len {
            if bytes[*pos..].starts_with(b"\"\"\"") {
                *pos += 3;
                return SyntaxKind::StringLiteral;
            }
            if bytes[*pos] == b'\\' && *pos + 1 < len {
                *pos += 2;
            } else {
                *pos += 1;
            }
        }
        return SyntaxKind::Invalid;
    }
    *pos += 1;
    while *pos < len {
        match bytes[*pos] {
            b'"' => {
                *pos += 1;
                return SyntaxKind::StringLiteral;
            }
            b'\\' => {
                *pos += 1;
                if *pos < len {
                    *pos += 1;
                }
            }
            b'\n' | b'\r' => return SyntaxKind::Invalid,
            _ => *pos += 1,
        }
    }
    SyntaxKind::Invalid
}

fn scan_char(src: &str, pos: &mut usize) -> SyntaxKind {
    let bytes = src.as_bytes();
    let len = src.len();
    *pos += 1;
    while *pos < len {
        match bytes[*pos] {
            b'\'' => {
                *pos += 1;
                return SyntaxKind::CharLiteral;
            }
            b'\\' => {
                *pos += 1;
                if *pos < len {
                    *pos += 1;
                }
            }
            b'\n' | b'\r' => return SyntaxKind::Invalid,
            _ => *pos += 1,
        }
    }
    SyntaxKind::Invalid
}

fn scan_number(src: &str, pos: &mut usize) -> SyntaxKind {
    let bytes = src.as_bytes();
    let len = src.len();
    let start = *pos;
    if bytes[start] == b'.' {
        *pos += 1;
        scan_digits(bytes, pos, |byte| byte.is_ascii_digit() || byte == b'_');
        scan_exponent(bytes, pos);
        return scan_float_suffix(bytes, pos);
    }
    if bytes[start] == b'0' && start + 1 < len {
        let next = bytes[start + 1];
        if next == b'x' || next == b'X' {
            *pos += 2;
            scan_digits(bytes, pos, |byte| byte.is_ascii_hexdigit() || byte == b'_');
            let mut floating = false;
            if *pos < len && bytes[*pos] == b'.' {
                floating = true;
                *pos += 1;
                scan_digits(bytes, pos, |byte| byte.is_ascii_hexdigit() || byte == b'_');
            }
            if *pos < len && matches!(bytes[*pos], b'p' | b'P') {
                floating = true;
                *pos += 1;
                if *pos < len && matches!(bytes[*pos], b'+' | b'-') {
                    *pos += 1;
                }
                scan_digits(bytes, pos, |byte| byte.is_ascii_digit() || byte == b'_');
            }
            if floating {
                return scan_float_suffix(bytes, pos);
            }
            return scan_integer_suffix(bytes, pos);
        }
        if next == b'b' || next == b'B' {
            *pos += 2;
            scan_digits(bytes, pos, |byte| {
                byte == b'0' || byte == b'1' || byte == b'_'
            });
            return scan_integer_suffix(bytes, pos);
        }
    }
    scan_digits(bytes, pos, |byte| byte.is_ascii_digit() || byte == b'_');
    let mut floating = false;
    if *pos < len && bytes[*pos] == b'.' {
        floating = true;
        *pos += 1;
        scan_digits(bytes, pos, |byte| byte.is_ascii_digit() || byte == b'_');
    }
    if *pos < len && matches!(bytes[*pos], b'e' | b'E') {
        floating = true;
        *pos += 1;
        if *pos < len && matches!(bytes[*pos], b'+' | b'-') {
            *pos += 1;
        }
        scan_digits(bytes, pos, |byte| byte.is_ascii_digit() || byte == b'_');
    }
    if floating {
        return scan_float_suffix(bytes, pos);
    }
    if *pos < len && matches!(bytes[*pos], b'f' | b'F' | b'd' | b'D') {
        return scan_float_suffix(bytes, pos);
    }
    scan_integer_suffix(bytes, pos)
}

fn scan_digits(bytes: &[u8], pos: &mut usize, predicate: impl Fn(u8) -> bool) {
    while *pos < bytes.len() && predicate(bytes[*pos]) {
        *pos += 1;
    }
}

fn scan_exponent(bytes: &[u8], pos: &mut usize) {
    if *pos < bytes.len() && matches!(bytes[*pos], b'e' | b'E') {
        *pos += 1;
        if *pos < bytes.len() && matches!(bytes[*pos], b'+' | b'-') {
            *pos += 1;
        }
        scan_digits(bytes, pos, |byte| byte.is_ascii_digit() || byte == b'_');
    }
}

fn scan_integer_suffix(bytes: &[u8], pos: &mut usize) -> SyntaxKind {
    if *pos < bytes.len() && matches!(bytes[*pos], b'l' | b'L') {
        *pos += 1;
        SyntaxKind::LongLiteral
    } else {
        SyntaxKind::IntLiteral
    }
}

fn scan_float_suffix(bytes: &[u8], pos: &mut usize) -> SyntaxKind {
    if *pos < bytes.len() {
        match bytes[*pos] {
            b'f' | b'F' => {
                *pos += 1;
                return SyntaxKind::FloatLiteral;
            }
            b'd' | b'D' => {
                *pos += 1;
                return SyntaxKind::DoubleLiteral;
            }
            _ => {}
        }
    }
    SyntaxKind::DoubleLiteral
}

fn scan_punct(input: &str) -> Option<(SyntaxKind, usize)> {
    use SyntaxKind::{
        Amp, AmpAmp, AmpEq, Arrow, At, Bang, BangEq, Caret, CaretEq, Colon, ColonColon, Comma, Dot,
        Ellipsis, Eq, EqEq, Gt, GtEq, LBrace, LBracket, LParen, Lt, LtEq, Minus, MinusEq,
        MinusMinus, Percent, PercentEq, Pipe, PipeEq, PipePipe, Plus, PlusEq, PlusPlus, Question,
        RBrace, RBracket, RParen, Semi, Shl, ShlEq, Shr, ShrEq, Slash, SlashEq, Star, StarEq,
        Tilde, Ushr, UshrEq,
    };
    const PUNCT: &[(&str, SyntaxKind)] = &[
        (">>>=", UshrEq),
        (">>>", Ushr),
        ("<<=", ShlEq),
        (">>=", ShrEq),
        ("...", Ellipsis),
        ("++", PlusPlus),
        ("--", MinusMinus),
        ("+=", PlusEq),
        ("-=", MinusEq),
        ("*=", StarEq),
        ("/=", SlashEq),
        ("%=", PercentEq),
        ("&=", AmpEq),
        ("|=", PipeEq),
        ("^=", CaretEq),
        ("==", EqEq),
        ("!=", BangEq),
        ("<=", LtEq),
        (">=", GtEq),
        ("&&", AmpAmp),
        ("||", PipePipe),
        ("<<", Shl),
        (">>", Shr),
        ("->", Arrow),
        ("::", ColonColon),
        ("+", Plus),
        ("-", Minus),
        ("*", Star),
        ("/", Slash),
        ("%", Percent),
        ("=", Eq),
        ("!", Bang),
        ("<", Lt),
        (">", Gt),
        ("&", Amp),
        ("|", Pipe),
        ("^", Caret),
        ("~", Tilde),
        (".", Dot),
        (",", Comma),
        (";", Semi),
        (":", Colon),
        ("?", Question),
        ("@", At),
        ("(", LParen),
        (")", RParen),
        ("{", LBrace),
        ("}", RBrace),
        ("[", LBracket),
        ("]", RBracket),
    ];
    PUNCT
        .iter()
        .find(|(text, _)| input.starts_with(text))
        .map(|(text, kind)| (*kind, text.len()))
}
