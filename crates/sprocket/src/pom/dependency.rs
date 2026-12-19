use std::collections::{BTreeMap, HashSet};

use crate::manifest::Exclusion;

use super::interpolate::interpolate;
use super::model::{Dependency, ManagedEntry, MavenScope, RawDependency, RawExclusion};

pub(super) fn build_dependency(
    raw: &RawDependency,
    properties: &BTreeMap<String, String>,
    managed: &BTreeMap<(String, String), ManagedEntry>,
) -> Option<Dependency> {
    let group_id = interpolate(raw.group_id.as_deref().unwrap_or_default(), properties);
    let artifact_id = interpolate(raw.artifact_id.as_deref().unwrap_or_default(), properties);
    if group_id.is_empty() || artifact_id.is_empty() {
        return None;
    }
    let managed_entry = managed.get(&(group_id.clone(), artifact_id.clone()));
    let version = raw
        .version
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty())
        .or_else(|| managed_entry.and_then(|entry| entry.version.clone()));
    let version = version?;
    let raw_scope = raw
        .scope
        .as_deref()
        .map(|value| interpolate(value, properties));
    let scope = match raw_scope.as_deref() {
        Some(value) if !value.is_empty() => MavenScope::parse(Some(value)),
        _ => managed_entry
            .and_then(|entry| entry.scope)
            .unwrap_or(MavenScope::Compile),
    };
    if scope == MavenScope::Import {
        return None;
    }
    let kind = raw
        .kind
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty())
        .or_else(|| managed_entry.and_then(|entry| entry.kind.clone()))
        .unwrap_or_else(|| "jar".to_owned());
    let classifier = raw
        .classifier
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty())
        .or_else(|| managed_entry.and_then(|entry| entry.classifier.clone()));
    let mut exclusions = normalize_exclusions(&raw.exclusions, properties);
    if let Some(entry) = managed_entry {
        exclusions.extend(entry.exclusions.clone());
    }
    let mut seen = HashSet::new();
    exclusions.retain(|exclusion| seen.insert(exclusion.clone()));

    let optional = parse_optional(raw.optional.as_deref())
        || managed_entry.is_some_and(|entry| entry.optional);

    Some(Dependency {
        group_id,
        artifact_id,
        version,
        scope,
        kind,
        classifier,
        optional,
        exclusions,
    })
}

pub(super) fn parse_optional(raw: Option<&str>) -> bool {
    raw.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1"))
}

pub(super) fn normalize_exclusions(
    raw: &[RawExclusion],
    properties: &BTreeMap<String, String>,
) -> Vec<Exclusion> {
    raw.iter()
        .map(|exclusion| {
            let group = exclusion
                .group_id
                .as_deref()
                .map(|value| interpolate(value, properties))
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "*".to_owned());
            let artifact = exclusion
                .artifact_id
                .as_deref()
                .map(|value| interpolate(value, properties))
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "*".to_owned());
            Exclusion { group, artifact }
        })
        .collect()
}
