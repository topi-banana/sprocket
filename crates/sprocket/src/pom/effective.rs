use std::collections::BTreeMap;

use anyhow::{Result, bail};

use super::coordinates::{ResolvedCoordinates, resolve_coordinates};
use super::dependency::build_dependency;
use super::interpolate::interpolate;
use super::managed::build_managed;
use super::model::{Dependency, EffectivePom, ManagedEntry, RawPom};

pub(crate) fn build_effective(
    raw: &RawPom,
    parent: Option<&EffectivePom>,
    load_bom: &mut dyn FnMut(&str, &str, &str) -> Result<EffectivePom>,
) -> Result<EffectivePom> {
    if raw.artifact_id.is_none() {
        bail!("POM is missing artifactId");
    }

    let ResolvedCoordinates {
        group_id,
        artifact_id,
        version,
        packaging,
        properties: final_props,
    } = resolve_coordinates(raw, parent);

    if group_id.is_empty() || artifact_id.is_empty() {
        bail!("POM is missing groupId or artifactId");
    }
    if version.contains("${") {
        bail!(
            "could not resolve version property in POM for {group_id}:{artifact_id}: `{version}`"
        );
    }

    let managed = build_managed(raw, parent, &final_props, load_bom)?;
    let dependencies = collect_dependencies(raw, parent, &final_props, &managed);
    let relocation = build_relocation(raw, &group_id, &artifact_id, &version, &final_props);

    Ok(EffectivePom {
        group_id,
        artifact_id,
        version,
        packaging,
        properties: final_props,
        managed,
        dependencies,
        relocation,
    })
}

fn collect_dependencies(
    raw: &RawPom,
    parent: Option<&EffectivePom>,
    properties: &BTreeMap<String, String>,
    managed: &BTreeMap<(String, String), ManagedEntry>,
) -> Vec<Dependency> {
    let mut dependencies = Vec::new();
    if let Some(parent) = parent {
        for dependency in &parent.dependencies {
            let mut dependency = dependency.clone();
            if let Some(entry) =
                managed.get(&(dependency.group_id.clone(), dependency.artifact_id.clone()))
            {
                if let Some(version) = &entry.version {
                    dependency.version.clone_from(version);
                }
            }
            dependencies.push(dependency);
        }
    }
    for raw_dependency in &raw.dependencies {
        if let Some(dependency) = build_dependency(raw_dependency, properties, managed) {
            dependencies.push(dependency);
        }
    }
    dependencies
}

fn build_relocation(
    raw: &RawPom,
    group_id: &str,
    artifact_id: &str,
    version: &str,
    properties: &BTreeMap<String, String>,
) -> Option<(String, String, String)> {
    let relocation = raw.relocation.as_ref()?;
    let new_group = interpolate(
        relocation.group_id.as_deref().unwrap_or(group_id),
        properties,
    );
    let new_artifact = interpolate(
        relocation.artifact_id.as_deref().unwrap_or(artifact_id),
        properties,
    );
    let new_version = interpolate(relocation.version.as_deref().unwrap_or(version), properties);
    Some((new_group, new_artifact, new_version))
}
