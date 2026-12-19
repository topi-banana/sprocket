use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Num(String),
    Qual(String),
}

#[derive(Debug, Clone)]
pub(super) struct MavenVersion {
    raw: String,
    tokens: Vec<Token>,
}

impl MavenVersion {
    pub(super) fn parse(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        let mut tokens = Vec::new();
        let mut chars = lower.chars().peekable();
        while let Some(&ch) = chars.peek() {
            if matches!(ch, '.' | '-' | '_') {
                chars.next();
                continue;
            }
            if ch.is_ascii_digit() {
                let mut value = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_digit() {
                        value.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                tokens.push(Token::Num(normalize_number(&value)));
            } else {
                let mut value = String::new();
                while let Some(&next) = chars.peek() {
                    if matches!(next, '.' | '-' | '_') || next.is_ascii_digit() {
                        break;
                    }
                    value.push(next);
                    chars.next();
                }
                let qualifier = normalize_qualifier(&value);
                tokens.push(Token::Qual(qualifier));
            }
        }
        Self {
            raw: raw.to_owned(),
            tokens,
        }
    }

    pub(super) fn as_str(&self) -> &str {
        &self.raw
    }

    pub(super) fn cmp_version(&self, other: &Self) -> Ordering {
        let max_len = self.tokens.len().max(other.tokens.len());
        for index in 0..max_len {
            let left = self.tokens.get(index);
            let right = other.tokens.get(index);
            let ordering = match (left, right) {
                (Some(a), Some(b)) => compare_tokens(a, b),
                (Some(Token::Num(a)), None) => compare_numbers(a, "0"),
                (Some(Token::Qual(a)), None) => compare_qualifiers(a, ""),
                (None, Some(Token::Num(b))) => compare_numbers("0", b),
                (None, Some(Token::Qual(b))) => compare_qualifiers("", b),
                (None, None) => Ordering::Equal,
            };
            if ordering != Ordering::Equal {
                return ordering;
            }
        }
        Ordering::Equal
    }
}

fn normalize_number(value: &str) -> String {
    let trimmed = value.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn normalize_qualifier(value: &str) -> String {
    match value {
        "ga" | "final" | "release" => String::new(),
        "cr" => "rc".to_owned(),
        "a" => "alpha".to_owned(),
        "b" => "beta".to_owned(),
        "m" => "milestone".to_owned(),
        other => other.to_owned(),
    }
}

fn qualifier_rank(value: &str) -> u8 {
    match value {
        "alpha" => 0,
        "beta" => 1,
        "milestone" => 2,
        "rc" => 3,
        "snapshot" => 4,
        "" => 5,
        "sp" => 6,
        _ => 7,
    }
}

fn compare_qualifiers(left: &str, right: &str) -> Ordering {
    let left_rank = qualifier_rank(left);
    let right_rank = qualifier_rank(right);
    match left_rank.cmp(&right_rank) {
        Ordering::Equal if left_rank == 7 => left.cmp(right),
        other => other,
    }
}

fn compare_numbers(left: &str, right: &str) -> Ordering {
    match left.len().cmp(&right.len()) {
        Ordering::Equal => left.cmp(right),
        other => other,
    }
}

fn compare_tokens(left: &Token, right: &Token) -> Ordering {
    match (left, right) {
        (Token::Num(a), Token::Num(b)) => compare_numbers(a, b),
        (Token::Qual(a), Token::Qual(b)) => compare_qualifiers(a, b),
        (Token::Num(_), Token::Qual(_)) => Ordering::Greater,
        (Token::Qual(_), Token::Num(_)) => Ordering::Less,
    }
}

pub(crate) fn compare_versions(left: &str, right: &str) -> Ordering {
    MavenVersion::parse(left).cmp_version(&MavenVersion::parse(right))
}
