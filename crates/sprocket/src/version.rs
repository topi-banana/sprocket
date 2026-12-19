use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Num(String),
    Qual(String),
}

#[derive(Debug, Clone)]
pub(crate) struct MavenVersion {
    raw: String,
    tokens: Vec<Token>,
}

impl MavenVersion {
    pub(crate) fn parse(raw: &str) -> Self {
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

    pub(crate) fn as_str(&self) -> &str {
        &self.raw
    }

    pub(crate) fn cmp_version(&self, other: &Self) -> Ordering {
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

pub(crate) fn is_dynamic_requirement(requirement: &str) -> bool {
    let req = requirement.trim();
    req.starts_with('[')
        || req.starts_with('(')
        || req == "*"
        || req == "+"
        || req.eq_ignore_ascii_case("latest.release")
        || req.eq_ignore_ascii_case("latest.integration")
        || req.eq_ignore_ascii_case("release")
        || req.eq_ignore_ascii_case("latest")
        || req.ends_with('+')
}

pub(crate) fn is_snapshot(version: &str) -> bool {
    version.to_ascii_uppercase().contains("SNAPSHOT")
}

pub(crate) fn version_matches(requirement: &str, version: &str) -> bool {
    let req = requirement.trim();
    if !is_dynamic_requirement(req) {
        return version.eq_ignore_ascii_case(req);
    }
    let candidate = MavenVersion::parse(version);
    let lower_req = req.to_ascii_lowercase();
    if lower_req == "*"
        || lower_req == "+"
        || lower_req == "latest.release"
        || lower_req == "latest.integration"
        || lower_req == "release"
        || lower_req == "latest"
    {
        if (lower_req == "latest.release" || lower_req == "release") && is_snapshot(version) {
            return false;
        }
        return true;
    }
    if let Some(prefix) = req.strip_suffix('+') {
        if prefix.is_empty() {
            return true;
        }
        return version.starts_with(prefix);
    }
    if req.starts_with('[') || req.starts_with('(') {
        return matches_ranges(req, &candidate);
    }
    version.eq_ignore_ascii_case(req)
}

fn matches_ranges(requirement: &str, candidate: &MavenVersion) -> bool {
    let bytes = requirement.as_bytes();
    let mut index = 0;
    let mut matched_any = false;
    let mut found_any = false;
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b',') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let start_char = bytes[index];
        if start_char != b'[' && start_char != b'(' {
            return false;
        }
        let start = index;
        index += 1;
        while index < bytes.len() && bytes[index] != b']' && bytes[index] != b')' {
            index += 1;
        }
        if index >= bytes.len() {
            return false;
        }
        let end_char = bytes[index];
        let inner = &requirement[start + 1..index];
        index += 1;
        found_any = true;
        if range_matches(inner, start_char == b'[', end_char == b']', candidate) {
            matched_any = true;
        }
    }
    found_any && matched_any
}

fn range_matches(
    inner: &str,
    lower_inclusive: bool,
    upper_inclusive: bool,
    candidate: &MavenVersion,
) -> bool {
    let Some((lower, upper)) = inner.split_once(',') else {
        if !lower_inclusive || !upper_inclusive {
            return false;
        }
        let version = inner.trim();
        return compare_versions(version, candidate.as_str()) == Ordering::Equal;
    };
    let lower = lower.trim();
    let upper = upper.trim();
    if !lower.is_empty() {
        let lower_version = MavenVersion::parse(lower);
        match candidate.cmp_version(&lower_version) {
            Ordering::Less => return false,
            Ordering::Equal if !lower_inclusive => return false,
            _ => {}
        }
    }
    if !upper.is_empty() {
        let upper_version = MavenVersion::parse(upper);
        match candidate.cmp_version(&upper_version) {
            Ordering::Greater => return false,
            Ordering::Equal if !upper_inclusive => return false,
            _ => {}
        }
    }
    true
}

pub(crate) fn select_version(requirement: &str, versions: &[String]) -> Option<String> {
    let req = requirement.trim();
    let include_snapshots = req.to_ascii_lowercase().contains("snapshot")
        || req.eq_ignore_ascii_case("latest.integration");
    let mut candidates: Vec<&String> = versions
        .iter()
        .filter(|version| version_matches(req, version))
        .filter(|version| include_snapshots || !is_snapshot(version))
        .collect();
    candidates.sort_by(|a, b| compare_versions(a, b));
    candidates.last().map(|version| (*version).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_common_maven_versions() {
        let ordered = [
            "1.0-alpha",
            "1.0-beta",
            "1.0-rc1",
            "1.0-SNAPSHOT",
            "1.0",
            "1.0-sp1",
            "1.0.1",
            "1.1",
            "2.0",
            "33.4.0-android",
            "33.4.0-jre",
        ];
        for window in ordered.windows(2) {
            assert_eq!(
                compare_versions(window[0], window[1]),
                Ordering::Less,
                "{} should be less than {}",
                window[0],
                window[1]
            );
        }
        assert_eq!(compare_versions("1.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("1.0-ga", "1.0"), Ordering::Equal);
        assert_eq!(compare_versions("1.0.Final", "1.0"), Ordering::Equal);
        assert_eq!(compare_versions("2.0.0.RELEASE", "2.0"), Ordering::Equal);
    }

    #[test]
    fn matches_ranges_and_prefixes() {
        assert!(version_matches("[1.0,2.0)", "1.5"));
        assert!(!version_matches("[1.0,2.0)", "2.0"));
        assert!(version_matches("(,1.0],[1.2,)", "1.0"));
        assert!(version_matches("(,1.0],[1.2,)", "1.5"));
        assert!(!version_matches("(,1.0],[1.2,)", "1.1"));
        assert!(version_matches("1.+", "1.9"));
        assert!(!version_matches("1.+", "2.0"));
        assert!(version_matches("latest.release", "3.2.1"));
        assert!(!version_matches("latest.release", "3.2.1-SNAPSHOT"));
    }

    #[test]
    fn selects_highest_matching_version() {
        let versions = vec![
            "1.0".to_owned(),
            "1.5".to_owned(),
            "2.0".to_owned(),
            "2.1-SNAPSHOT".to_owned(),
        ];
        assert_eq!(select_version("1.+", &versions).as_deref(), Some("1.5"));
        assert_eq!(select_version("*", &versions).as_deref(), Some("2.0"));
        assert_eq!(
            select_version("latest.integration", &versions).as_deref(),
            Some("2.1-SNAPSHOT")
        );
    }
}
