use std::collections::BTreeMap;

use super::interpolate::interpolate;
use super::model::{EffectivePom, RawPom};

pub(super) struct ResolvedCoordinates {
    pub(super) group_id: String,
    pub(super) artifact_id: String,
    pub(super) version: String,
    pub(super) packaging: String,
    pub(super) properties: BTreeMap<String, String>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn resolve_coordinates(
    raw: &RawPom,
    parent: Option<&EffectivePom>,
) -> ResolvedCoordinates {
    let mut properties = BTreeMap::new();
    if let Some(parent) = parent {
        properties.extend(parent.properties.clone());
    }
    properties.extend(raw.properties.clone());

    let parent_group = parent
        .map(|pom| pom.group_id.clone())
        .or_else(|| raw.parent.as_ref().map(|parent| parent.group_id.clone()));
    let parent_artifact = parent
        .map(|pom| pom.artifact_id.clone())
        .or_else(|| raw.parent.as_ref().map(|parent| parent.artifact_id.clone()));
    let parent_version = parent
        .map(|pom| pom.version.clone())
        .or_else(|| raw.parent.as_ref().map(|parent| parent.version.clone()));

    let mut group_id = raw
        .group_id
        .clone()
        .or_else(|| parent.map(|pom| pom.group_id.clone()))
        .unwrap_or_default();
    let mut artifact_id = raw.artifact_id.clone().unwrap_or_default();
    let mut version = raw
        .version
        .clone()
        .or_else(|| parent.map(|pom| pom.version.clone()))
        .unwrap_or_default();
    let mut packaging = raw.packaging.clone().unwrap_or_else(|| "jar".to_owned());

    let mut final_props = properties.clone();
    for _ in 0..30 {
        let lookup = build_lookup(
            &properties,
            &group_id,
            &artifact_id,
            &version,
            &packaging,
            parent_group.as_deref(),
            parent_artifact.as_deref(),
            parent_version.as_deref(),
        );
        let new_group = interpolate(raw.group_id.as_deref().unwrap_or(&group_id), &lookup);
        let new_group = if raw.group_id.is_none() {
            parent.map_or(new_group, |pom| pom.group_id.clone())
        } else {
            new_group
        };
        let new_artifact = interpolate(raw.artifact_id.as_deref().unwrap_or(&artifact_id), &lookup);
        let new_version = if let Some(raw_version) = &raw.version {
            interpolate(raw_version, &lookup)
        } else {
            parent.map_or_else(|| interpolate(&version, &lookup), |pom| pom.version.clone())
        };
        let new_packaging = interpolate(&packaging, &lookup);

        let mut changed = false;
        let mut updates = Vec::with_capacity(properties.len());
        for (key, value) in &properties {
            if key.starts_with("project.")
                || key.starts_with("pom.")
                || key == "groupId"
                || key == "artifactId"
                || key == "version"
                || key.starts_with("parent.")
            {
                continue;
            }
            let new_value = interpolate(value, &lookup);
            if &new_value != value {
                updates.push((key.clone(), new_value));
            }
        }
        for (key, value) in updates {
            if properties.get(&key) != Some(&value) {
                properties.insert(key, value);
                changed = true;
            }
        }
        if new_group != group_id {
            group_id = new_group;
            changed = true;
        }
        if new_artifact != artifact_id {
            artifact_id = new_artifact;
            changed = true;
        }
        if new_version != version {
            version = new_version;
            changed = true;
        }
        if new_packaging != packaging {
            packaging = new_packaging;
            changed = true;
        }
        final_props = build_lookup(
            &properties,
            &group_id,
            &artifact_id,
            &version,
            &packaging,
            parent_group.as_deref(),
            parent_artifact.as_deref(),
            parent_version.as_deref(),
        );
        if !changed {
            break;
        }
    }

    ResolvedCoordinates {
        group_id,
        artifact_id,
        version,
        packaging,
        properties: final_props,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_lookup(
    properties: &BTreeMap<String, String>,
    group_id: &str,
    artifact_id: &str,
    version: &str,
    packaging: &str,
    parent_group: Option<&str>,
    parent_artifact: Option<&str>,
    parent_version: Option<&str>,
) -> BTreeMap<String, String> {
    let mut lookup = properties.clone();
    lookup.insert("project.groupId".to_owned(), group_id.to_owned());
    lookup.insert("pom.groupId".to_owned(), group_id.to_owned());
    lookup.insert("groupId".to_owned(), group_id.to_owned());
    lookup.insert("project.artifactId".to_owned(), artifact_id.to_owned());
    lookup.insert("pom.artifactId".to_owned(), artifact_id.to_owned());
    lookup.insert("artifactId".to_owned(), artifact_id.to_owned());
    lookup.insert("project.version".to_owned(), version.to_owned());
    lookup.insert("pom.version".to_owned(), version.to_owned());
    lookup.insert("version".to_owned(), version.to_owned());
    lookup.insert("project.packaging".to_owned(), packaging.to_owned());
    if let Some(parent_group) = parent_group {
        lookup.insert("project.parent.groupId".to_owned(), parent_group.to_owned());
        lookup.insert("parent.groupId".to_owned(), parent_group.to_owned());
    }
    if let Some(parent_artifact) = parent_artifact {
        lookup.insert(
            "project.parent.artifactId".to_owned(),
            parent_artifact.to_owned(),
        );
        lookup.insert("parent.artifactId".to_owned(), parent_artifact.to_owned());
    }
    if let Some(parent_version) = parent_version {
        lookup.insert(
            "project.parent.version".to_owned(),
            parent_version.to_owned(),
        );
        lookup.insert("parent.version".to_owned(), parent_version.to_owned());
    }
    lookup
}
