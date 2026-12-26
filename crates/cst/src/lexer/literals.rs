use crate::SyntaxKind;

pub(super) fn scan_string(src: &str, pos: &mut usize, triple: bool) -> SyntaxKind {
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

pub(super) fn scan_char(src: &str, pos: &mut usize) -> SyntaxKind {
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

pub(super) fn scan_number(src: &str, pos: &mut usize) -> SyntaxKind {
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
