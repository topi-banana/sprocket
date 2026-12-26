use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::manifest::{Manifest, NormalizedDependency};

/// Compute the feature map for a manifest, including implicit features created
/// by optional dependencies. Feature definitions are validated along the way.
pub(crate) fn effective_features(manifest: &Manifest) -> Result<BTreeMap<String, Vec<String>>> {
    let dependencies = all_dependencies(manifest)?;
    let mut all_keys = BTreeSet::new();
    let mut optional_keys = BTreeSet::new();
    for dependency in &dependencies {
        all_keys.insert(dependency.key.clone());
        if dependency.optional {
            optional_keys.insert(dependency.key.clone());
        }
        for feature in &dependency.features {
            validate_feature_name(feature)?;
        }
    }

    let mut explicit = BTreeMap::new();
    for (name, entries) in &manifest.features {
        validate_feature_name(name)?;
        let mut cleaned = Vec::with_capacity(entries.len());
        for entry in entries {
            let entry = entry.trim();
            if entry.is_empty() {
                bail!("feature `{name}` contains an empty feature entry");
            }
            cleaned.push(entry.to_owned());
        }
        explicit.insert(name.clone(), cleaned);
    }

    let mut suppressed_implicit = BTreeSet::new();
    for (feature, entries) in &explicit {
        for entry in entries {
            if let Some(dep_key) = entry.strip_prefix("dep:") {
                validate_dep_reference(feature, dep_key, &all_keys, &optional_keys, true)?;
                suppressed_implicit.insert(dep_key.to_owned());
            } else if let Some((dependency, dependency_feature)) = entry.split_once('/') {
                let (dep_key, weak) = dependency
                    .strip_suffix('?')
                    .map_or((dependency, false), |stripped| (stripped, true));
                validate_dep_reference(feature, dep_key, &all_keys, &optional_keys, false)?;
                if weak && !optional_keys.contains(dep_key) {
                    bail!(
                        "feature `{feature}` includes `{entry}`, but `{dep_key}` is not an optional dependency"
                    );
                }
                validate_feature_name(dependency_feature)?;
            } else {
                validate_feature_name(entry)?;
            }
        }
    }

    let mut effective = explicit;
    for key in &optional_keys {
        if !effective.contains_key(key) && !suppressed_implicit.contains(key) {
            effective.insert(key.clone(), vec![format!("dep:{key}")]);
        }
    }

    for (feature, entries) in &effective {
        for entry in entries {
            if entry.starts_with("dep:") || entry.contains('/') {
                continue;
            }
            if !effective.contains_key(entry) {
                bail!("feature `{feature}` includes `{entry}`, but `{entry}` is not a feature");
            }
        }
    }

    Ok(effective)
}

pub(crate) fn validate_manifest_features(manifest: &Manifest) -> Result<()> {
    effective_features(manifest).map(|_| ())
}

fn validate_feature_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.trim() != name
        || name.contains(['/', '?', ','])
        || name.chars().any(char::is_whitespace)
    {
        bail!(
            "invalid feature name `{name}`: feature names must not be empty or contain whitespace, `/`, `?`, or `,`"
        );
    }
    Ok(())
}

fn validate_dep_reference(
    feature: &str,
    dep_key: &str,
    all_keys: &BTreeSet<String>,
    optional_keys: &BTreeSet<String>,
    require_optional: bool,
) -> Result<()> {
    if dep_key.is_empty() {
        bail!("feature `{feature}` contains an empty dependency reference");
    }
    if !all_keys.contains(dep_key) {
        bail!("feature `{feature}` references `{dep_key}`, but `{dep_key}` is not a dependency");
    }
    if require_optional && !optional_keys.contains(dep_key) {
        bail!(
            "feature `{feature}` references `{dep_key}`, but `{dep_key}` is not an optional dependency"
        );
    }
    Ok(())
}

pub(super) fn all_dependencies(manifest: &Manifest) -> Result<Vec<NormalizedDependency>> {
    let mut dependencies = Vec::new();
    dependencies.extend(manifest.main_dependencies()?);
    dependencies.extend(manifest.dev_dependencies()?);
    dependencies.extend(manifest.build_dependencies()?);
    dependencies.extend(manifest.annotation_processors()?);
    Ok(dependencies)
}
