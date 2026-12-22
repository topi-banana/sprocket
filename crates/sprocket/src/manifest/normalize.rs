use anyhow::{Result, bail};

use super::aliases::lookup_alias;
use super::dependency::{DependencySpec, NormalizedDependency};
use super::exclusion::normalize_exclusion;

#[allow(clippy::too_many_lines)]
pub(crate) fn normalize_dependency(
    key: &str,
    spec: &DependencySpec,
    section: &str,
) -> Result<NormalizedDependency> {
    let key = key.trim();
    let (key_group, key_artifact, key_version) = parse_dependency_key(key);

    let (
        version,
        group,
        artifact,
        scope,
        classifier,
        kind,
        excludes,
        transitive,
        force,
        optional,
        features,
        default_features,
        path,
    ) = match spec {
        DependencySpec::Version(version) => (
            Some(version.trim().to_owned()),
            key_group,
            key_artifact,
            None,
            None,
            None,
            Vec::new(),
            true,
            false,
            false,
            Vec::new(),
            true,
            None,
        ),
        DependencySpec::Table(table) => {
            if table.workspace {
                bail!(
                    "dependency `{key}` in [{section}] inherits from workspace.dependencies, but no workspace root was found"
                );
            }
            let version = table
                .version
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .or(key_version);
            let group = table
                .group
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .or(key_group);
            let artifact = if let Some(artifact) = table
                .artifact
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                Some(artifact.to_owned())
            } else if key.contains(':') {
                key_artifact
            } else {
                Some(key.to_owned())
            };
            (
                version,
                group,
                artifact,
                table.scope.clone(),
                table.classifier.clone(),
                table.kind.clone(),
                table.excludes.clone(),
                table.transitive.unwrap_or(true),
                table.force,
                table.optional,
                table
                    .features
                    .iter()
                    .map(|feature| feature.trim().to_owned())
                    .filter(|feature| !feature.is_empty())
                    .collect(),
                table.default_features.unwrap_or(true),
                table
                    .path
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned),
            )
        }
    };

    let (group, artifact) = match (group, artifact) {
        (Some(group), Some(artifact)) => (group, artifact),
        (None, Some(artifact)) => {
            if let Some((alias_group, alias_artifact)) = lookup_alias(&artifact) {
                (alias_group.to_owned(), alias_artifact.to_owned())
            } else {
                (artifact.clone(), artifact)
            }
        }
        (Some(group), None) => (group, key.to_owned()),
        (None, None) => {
            bail!("dependency `{key}` in [{section}] is missing a group and artifact");
        }
    };

    if group.is_empty() || artifact.is_empty() {
        bail!("dependency `{key}` in [{section}] has an empty group or artifact");
    }
    if group.contains([':', '/', '\\']) || artifact.contains([':', '/', '\\']) {
        bail!("dependency `{key}` in [{section}] has an invalid Maven coordinate");
    }
    if let Some(version) = &version {
        if version.is_empty() {
            bail!("dependency `{key}` in [{section}] has an empty version");
        }
    }
    if path.is_none() && version.is_none() {
        bail!("dependency `{key}` in [{section}] is missing a version");
    }

    let mut exclusions = Vec::with_capacity(excludes.len());
    for exclusion in excludes {
        exclusions.push(normalize_exclusion(&exclusion)?);
    }

    Ok(NormalizedDependency {
        key: key.to_owned(),
        group,
        artifact,
        version,
        scope,
        classifier,
        kind,
        exclusions,
        transitive,
        force,
        optional,
        features,
        default_features,
        path,
    })
}

fn parse_dependency_key(key: &str) -> (Option<String>, Option<String>, Option<String>) {
    let mut parts = key.split(':').map(str::trim);
    let first = parts.next().unwrap_or_default();
    let second = parts.next();
    let third = parts.next();
    match (second, third) {
        (Some(artifact), Some(version)) if !artifact.is_empty() && !version.is_empty() => (
            Some(first.to_owned()),
            Some(artifact.to_owned()),
            Some(version.to_owned()),
        ),
        (Some(artifact), _) if !artifact.is_empty() => {
            (Some(first.to_owned()), Some(artifact.to_owned()), None)
        }
        _ => (None, Some(first.to_owned()), None),
    }
}
