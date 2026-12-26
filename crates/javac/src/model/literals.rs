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
    let (digits, radix) = if let Some(rest) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        (rest, 16)
    } else if let Some(rest) = cleaned
        .strip_prefix("0b")
        .or_else(|| cleaned.strip_prefix("0B"))
    {
        (rest, 2)
    } else if cleaned.starts_with('0')
        && cleaned.len() > 1
        && cleaned.chars().all(|ch| ch.is_ascii_digit())
    {
        (&cleaned[1..], 8)
    } else {
        (cleaned.as_str(), 10)
    };
    let digits = digits.trim_end_matches(['l', 'L']);
    if let Ok(value) = i64::from_str_radix(digits, radix) {
        return Some(value);
    }
    // Unsigned 32/64-bit literals such as 0xFFFFFFFF.
    if radix == 16 && digits.len() == 16 {
        return u64::from_str_radix(digits, 16)
            .ok()
            .map(|value| value as i64);
    }
    u32::from_str_radix(digits, radix)
        .ok()
        .map(|value| i64::from(value as i32))
}
pub(crate) fn parse_float(text: &str) -> Option<f32> {
    let cleaned: String = text
        .chars()
        .filter(|&ch| ch != '_')
        .collect::<String>()
        .trim_end_matches(['f', 'F'])
        .to_string();
    cleaned.parse::<f32>().ok()
}
pub(crate) fn parse_double(text: &str) -> Option<f64> {
    let cleaned: String = text
        .chars()
        .filter(|&ch| ch != '_')
        .collect::<String>()
        .trim_end_matches(['d', 'D'])
        .to_string();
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
