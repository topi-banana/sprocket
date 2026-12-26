use super::*;

pub(crate) fn non_trivia_text(node: &SyntaxNode) -> String {
    let mut text = String::new();
    for token in node.descendant_tokens() {
        if !token.kind().is_trivia() {
            text.push_str(token.text());
        }
    }
    text
}
pub(crate) fn parse_int(text: &str) -> Option<i64> {
    let cleaned: String = text.chars().filter(|&ch| ch != '_').collect();
    let unsigned = cleaned.trim_end_matches(['l', 'L']);
    let (digits, radix) = if let Some(rest) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        (rest, 16)
    } else if let Some(rest) = unsigned
        .strip_prefix("0b")
        .or_else(|| unsigned.strip_prefix("0B"))
    {
        (rest, 2)
    } else if unsigned.starts_with('0')
        && unsigned.len() > 1
        && unsigned.chars().all(|ch| ch.is_ascii_digit())
    {
        (&unsigned[1..], 8)
    } else {
        (unsigned, 10)
    };
    if let Ok(value) = i64::from_str_radix(digits, radix) {
        return Some(value);
    }
    // Unsigned 32/64-bit literals such as 0xFFFFFFFF.
    if let Ok(value) = u64::from_str_radix(digits, radix) {
        return Some(value as i64);
    }
    if let Ok(value) = u32::from_str_radix(digits, radix) {
        return Some(i64::from(value as i32));
    }
    i128::from_str_radix(digits, radix)
        .ok()
        .map(|value| value as i64)
}
fn parse_hex_float_bits(text: &str, mantissa_bits: u32, exp_bits: u32) -> Option<u64> {
    let mut body = text;
    let mut negative = false;
    if let Some(rest) = body.strip_prefix('-') {
        negative = true;
        body = rest;
    } else if let Some(rest) = body.strip_prefix('+') {
        body = rest;
    }
    let body = body
        .strip_prefix("0x")
        .or_else(|| body.strip_prefix("0X"))?;
    let (mantissa, exponent) = match body.find(['p', 'P']) {
        Some(index) => (&body[..index], &body[index + 1..]),
        None => (body, "0"),
    };
    let exponent_clean: String = exponent.chars().filter(|&ch| ch != '_').collect();
    let exponent = exponent_clean.parse::<i64>().ok()?;
    let (int_part, frac_part) = match mantissa.find('.') {
        Some(index) => (&mantissa[..index], &mantissa[index + 1..]),
        None => (mantissa, ""),
    };
    let mut digits = String::new();
    let mut frac_len: i64 = 0;
    for ch in int_part.chars().chain(frac_part.chars()) {
        if ch == '_' {
            continue;
        }
        let digit = ch.to_digit(16)?;
        digits.push(char::from_digit(digit, 16).unwrap_or('0'));
    }
    for ch in frac_part.chars() {
        if ch != '_' {
            let _ = ch.to_digit(16)?;
            frac_len += 1;
        }
    }
    let digits = digits.trim_start_matches('0');
    let sign_mask: u64 = if mantissa_bits == 53 {
        1u64 << 63
    } else {
        1u64 << 31
    };
    if digits.is_empty() {
        return Some(if negative { sign_mask } else { 0 });
    }
    let prefix_len = digits.len().min(32);
    let mut prefix: u128 = 0;
    for ch in digits.chars().take(prefix_len) {
        let digit = ch.to_digit(16)?;
        prefix = (prefix << 4) | u128::from(digit);
    }
    let sticky = digits.chars().skip(prefix_len).any(|ch| ch != '0');
    let bitlen = 128 - prefix.leading_zeros();
    let shift = exponent.saturating_add(
        4i64.saturating_mul((digits.len() as i64) - (prefix_len as i64) - frac_len),
    );
    let bias: i128 = if mantissa_bits == 53 { 1023 } else { 127 };
    let subnormal_lsb: i128 = if mantissa_bits == 53 { -1074 } else { -149 };
    let max_exp_field: u64 = if exp_bits == 11 { 0x7ff } else { 0xff };
    let precision = mantissa_bits as i128;
    let top_exp = i128::from(shift) + i128::from(bitlen) - 1;
    let sign = if negative { sign_mask } else { 0 };
    if top_exp > bias {
        return Some(sign | (max_exp_field << (mantissa_bits - 1)));
    }
    if top_exp >= 1 - bias {
        let shift_bits = i128::from(bitlen) - precision;
        let mut sig = if shift_bits > 0 {
            round_shift_u128(prefix, shift_bits as u32, sticky)
        } else {
            prefix << ((-shift_bits) as u32)
        };
        let mut top_exp = top_exp;
        if sig >= (1u128 << mantissa_bits) {
            sig >>= 1;
            top_exp += 1;
            if top_exp > bias {
                return Some(sign | (max_exp_field << (mantissa_bits - 1)));
            }
        }
        let exponent_field = (top_exp + bias) as u64;
        let fraction_mask = (1u64 << (mantissa_bits - 1)) - 1;
        let fraction = (sig as u64) & fraction_mask;
        return Some(sign | (exponent_field << (mantissa_bits - 1)) | fraction);
    }
    let k = i128::from(shift) - subnormal_lsb;
    let q: u128 = if k >= 0 {
        prefix << (k as u32)
    } else {
        let right = (-k) as u32;
        round_shift_u128(prefix, right, sticky)
    };
    Some(sign | (q as u64))
}
fn round_shift_u128(value: u128, shift: u32, sticky: bool) -> u128 {
    if shift == 0 {
        return value;
    }
    if shift > 128 {
        return 0;
    }
    if shift == 128 {
        let half = 1u128 << 127;
        let round_up = value > half || (value == half && sticky);
        return u128::from(round_up);
    }
    let q = value >> shift;
    let rem = value & ((1u128 << shift) - 1);
    let half = 1u128 << (shift - 1);
    let round_up = rem > half || (rem == half && (sticky || (q & 1) == 1));
    q + u128::from(round_up)
}
pub(crate) fn parse_float(text: &str) -> Option<f32> {
    let cleaned: String = text
        .chars()
        .filter(|&ch| ch != '_')
        .collect::<String>()
        .trim_end_matches(['f', 'F'])
        .to_string();
    if cleaned.starts_with("0x") || cleaned.starts_with("0X") {
        let bits = parse_hex_float_bits(&cleaned, 24, 8)?;
        return Some(f32::from_bits(bits as u32));
    }
    cleaned.parse::<f32>().ok()
}
pub(crate) fn parse_double(text: &str) -> Option<f64> {
    let cleaned: String = text
        .chars()
        .filter(|&ch| ch != '_')
        .collect::<String>()
        .trim_end_matches(['d', 'D'])
        .to_string();
    if cleaned.starts_with("0x") || cleaned.starts_with("0X") {
        let bits = parse_hex_float_bits(&cleaned, 53, 11)?;
        return Some(f64::from_bits(bits));
    }
    cleaned.parse::<f64>().ok()
}
pub(crate) fn parse_char(text: &str) -> Option<u32> {
    let inner = text.strip_prefix('\'')?.strip_suffix('\'')?;
    parse_escaped_char_seq(inner)
        .and_then(|mut chars| chars.pop())
        .map(|ch| ch as u32)
}
pub(crate) fn parse_string(text: &str) -> Option<String> {
    if let Some(inner) = text
        .strip_prefix("\"\"\"")
        .and_then(|raw| raw.strip_suffix("\"\"\""))
    {
        return parse_text_block(inner);
    }
    let raw = text.strip_prefix('"')?.strip_suffix('"')?;
    let chars = parse_escaped_char_seq(raw)?;
    Some(chars.into_iter().collect())
}
pub(crate) fn parse_text_block(raw: &str) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut rest = normalized.as_str();
    if let Some(newline) = rest.find('\n') {
        let prefix = &rest[..newline];
        if prefix
            .chars()
            .all(|ch| ch == ' ' || ch == '\t' || ch == '\u{0c}')
        {
            rest = &rest[newline + 1..];
        }
    }
    let lines: Vec<&str> = rest.split('\n').collect();
    let indent_of = |line: &str| {
        line.chars()
            .take_while(|ch| *ch == ' ' || *ch == '\t' || *ch == '\u{0c}')
            .count()
    };
    let blank = |line: &str| line.trim_matches([' ', '\t', '\u{0c}']).is_empty();
    let mut min_indent = usize::MAX;
    for (index, line) in lines.iter().enumerate() {
        if !blank(line) || index + 1 == lines.len() {
            min_indent = min_indent.min(indent_of(line));
        }
    }
    if min_indent == usize::MAX {
        min_indent = 0;
    }
    let mut stripped = Vec::with_capacity(lines.len());
    for line in &lines {
        let indent = indent_of(line);
        let remove = indent.min(min_indent);
        let mut value = String::new();
        for (position, ch) in line.chars().enumerate() {
            if position >= remove {
                value.push(ch);
            }
        }
        while value.ends_with([' ', '\t', '\u{0c}']) {
            value.pop();
        }
        stripped.push(value);
    }
    let joined = stripped.join("\n");
    let chars = parse_escaped_char_seq(&joined)?;
    Some(chars.into_iter().collect())
}
pub(crate) fn parse_escaped_char_seq(raw: &str) -> Option<Vec<char>> {
    let mut chars = Vec::new();
    let mut iter = raw.chars();
    while let Some(ch) = iter.next() {
        if ch != '\\' {
            chars.push(ch);
            continue;
        }
        let escape = iter.next()?;
        match escape {
            'n' => chars.push('\n'),
            'r' => chars.push('\r'),
            't' => chars.push('\t'),
            'b' => chars.push('\u{08}'),
            'f' => chars.push('\u{0c}'),
            '"' => chars.push('"'),
            '\'' => chars.push('\''),
            '\\' => chars.push('\\'),
            's' => chars.push(' '),
            '\n' => {}
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    hex.push(iter.next()?);
                }
                let value = u32::from_str_radix(&hex, 16).ok()?;
                chars.push(char::from_u32(value)?);
            }
            digit @ '0'..='7' => {
                let mut value = digit.to_digit(8)?;
                for _ in 0..2 {
                    if let Some(next) = iter.clone().next()
                        && let Some(digit) = next.to_digit(8)
                    {
                        iter.next();
                        value = value * 8 + digit;
                    }
                }
                chars.push(char::from_u32(value)?);
            }
            other => chars.push(other),
        }
    }
    Some(chars)
}
