use std::cmp::Ordering;

use super::compare::{MavenVersion, compare_versions};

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

fn is_snapshot(version: &str) -> bool {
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
