//! Variant-name derivations for grammar nodes, tokens, and symbols.

pub(super) fn is_plain_keyword(name: &str) -> bool {
    name != "ident" && !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphabetic())
}

fn pascal_case(name: &str) -> String {
    let mut result = String::new();
    for part in name.split('_') {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            result.push(first.to_ascii_uppercase());
            for ch in chars {
                result.push(ch);
            }
        }
    }
    result
}

pub(super) fn node_variant(name: &str) -> String {
    pascal_case(name)
}

pub(super) fn token_variant(name: &str) -> String {
    if let Some(symbol) = symbol_variant(name) {
        return symbol.to_owned();
    }
    if name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
    {
        if is_plain_keyword(name) && !matches!(name, "ident" | "literal") {
            return format!("Kw{}", pascal_case(name));
        }
        return pascal_case(name);
    }
    // Fallback for multi-word punctuation or contextual keywords.
    let mut result = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            result.push(ch.to_ascii_uppercase());
        } else {
            result.push_str(symbol_variant(&ch.to_string()).unwrap_or("Punct"));
        }
    }
    result
}

fn symbol_variant(text: &str) -> Option<&'static str> {
    Some(match text {
        "+" => "Plus",
        "-" => "Minus",
        "*" => "Star",
        "/" => "Slash",
        "%" => "Percent",
        "=" => "Eq",
        "==" => "EqEq",
        "!=" => "BangEq",
        "!" => "Bang",
        "<" => "Lt",
        "<=" => "LtEq",
        ">" => "Gt",
        ">=" => "GtEq",
        "<<" => "Shl",
        ">>" => "Shr",
        ">>>" => "Ushr",
        "&" => "Amp",
        "&&" => "AmpAmp",
        "|" => "Pipe",
        "||" => "PipePipe",
        "^" => "Caret",
        "~" => "Tilde",
        "++" => "PlusPlus",
        "--" => "MinusMinus",
        "+=" => "PlusEq",
        "-=" => "MinusEq",
        "*=" => "StarEq",
        "/=" => "SlashEq",
        "%=" => "PercentEq",
        "&=" => "AmpEq",
        "|=" => "PipeEq",
        "^=" => "CaretEq",
        "<<=" => "ShlEq",
        ">>=" => "ShrEq",
        ">>>=" => "UshrEq",
        "." => "Dot",
        "," => "Comma",
        ";" => "Semi",
        ":" => "Colon",
        "::" => "ColonColon",
        "?" => "Question",
        "->" => "Arrow",
        "@" => "At",
        "..." => "Ellipsis",
        "(" => "LParen",
        ")" => "RParen",
        "{" => "LBrace",
        "}" => "RBrace",
        "[" => "LBracket",
        "]" => "RBracket",
        _ => return None,
    })
}
