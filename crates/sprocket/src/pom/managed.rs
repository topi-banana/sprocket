use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use super::dependency::{normalize_exclusions, parse_optional};
use super::interpolate::interpolate;
use super::model::{EffectivePom, ManagedEntry, MavenScope, RawDependency, RawPom};

pub(super) fn build_managed(
    raw: &RawPom,
    parent: Option<&EffectivePom>,
    properties: &BTreeMap<String, String>,
    load_bom: &mut dyn FnMut(&str, &str, &str) -> Result<EffectivePom>,
) -> Result<BTreeMap<(String, String), ManagedEntry>> {
    let mut imports: BTreeMap<(String, String), ManagedEntry> = BTreeMap::new();
    let mut explicit: BTreeMap<(String, String), ManagedEntry> = BTreeMap::new();

    for raw_dependency in &raw.dependency_management {
        let group_id = interpolate(
            raw_dependency.group_id.as_deref().unwrap_or_default(),
            properties,
        );
        let artifact_id = interpolate(
            raw_dependency.artifact_id.as_deref().unwrap_or_default(),
            properties,
        );
        if group_id.is_empty() || artifact_id.is_empty() {
            continue;
        }
        let kind = raw_dependency
            .kind
            .as_deref()
            .map(|value| interpolate(value, properties))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "jar".to_owned());
        let scope = MavenScope::parse(
            raw_dependency
                .scope
                .as_deref()
                .map(|value| interpolate(value, properties))
                .as_deref(),
        );
        if scope == MavenScope::Import && kind == "pom" {
            let Some(version) = raw_dependency
                .version
                .as_deref()
                .map(|value| interpolate(value, properties))
                .filter(|value| !value.is_empty())
            else {
                bail!("imported BOM {group_id}:{artifact_id} is missing a version");
            };
            let bom = load_bom(&group_id, &artifact_id, &version).with_context(|| {
                format!("failed to load imported BOM {group_id}:{artifact_id}:{version}")
            })?;
            for (key, entry) in &bom.managed {
                imports.entry(key.clone()).or_insert_with(|| entry.clone());
            }
            continue;
        }
        let entry = managed_entry(
            raw_dependency,
            properties,
            &group_id,
            &artifact_id,
            scope,
            &kind,
        );
        explicit.insert((group_id, artifact_id), entry);
    }

    let mut managed = BTreeMap::new();
    if let Some(parent) = parent {
        managed.extend(parent.managed.clone());
    }
    managed.extend(imports);
    managed.extend(explicit);
    Ok(managed)
}

fn managed_entry(
    raw: &RawDependency,
    properties: &BTreeMap<String, String>,
    group_id: &str,
    artifact_id: &str,
    scope: MavenScope,
    kind: &str,
) -> ManagedEntry {
    let version = raw
        .version
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty());
    let classifier = raw
        .classifier
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty());
    let exclusions = normalize_exclusions(&raw.exclusions, properties);
    ManagedEntry {
        version,
        scope: raw.scope.as_ref().map(|_| scope),
        kind: Some(kind.to_owned()),
        classifier,
        optional: parse_optional(raw.optional.as_deref()),
        exclusions: exclusions
            .into_iter()
            .filter(|_| !group_id.is_empty() && !artifact_id.is_empty())
            .collect(),
    }
}
