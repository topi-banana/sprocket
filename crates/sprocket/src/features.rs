use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::manifest::{Manifest, NormalizedDependency};
use crate::workspace::Workspace;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FeatureOptions {
    /// Raw `--features` arguments. Each argument may be comma or space separated.
    pub(crate) features: Vec<String>,
    pub(crate) all_features: bool,
    pub(crate) no_default_features: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MemberFeatures {
    pub(crate) enabled: BTreeSet<String>,
    pub(crate) optional_dependencies: BTreeSet<String>,
}

impl MemberFeatures {
    pub(crate) fn names(&self) -> Vec<String> {
        self.enabled.iter().cloned().collect()
    }

    pub(crate) fn dependency_enabled(&self, key: &str, optional: bool) -> bool {
        !optional || self.optional_dependencies.contains(key)
    }
}

#[derive(Debug, Clone)]
struct DependencyEdge {
    key: String,
    optional: bool,
    target: Option<usize>,
    features: Vec<String>,
    default_features: bool,
}

#[derive(Debug, Clone)]
struct MemberFeatureData {
    features: BTreeMap<String, Vec<String>>,
    deps: Vec<DependencyEdge>,
}

impl MemberFeatureData {
    fn has_feature(&self, feature: &str) -> bool {
        self.features.contains_key(feature)
    }

    fn dependency_is_optional(&self, key: &str) -> bool {
        self.deps
            .iter()
            .any(|dependency| dependency.optional && dependency.key == key)
    }
}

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

pub(crate) fn all_dependencies(manifest: &Manifest) -> Result<Vec<NormalizedDependency>> {
    let mut dependencies = Vec::new();
    dependencies.extend(manifest.main_dependencies()?);
    dependencies.extend(manifest.dev_dependencies()?);
    dependencies.extend(manifest.build_dependencies()?);
    dependencies.extend(manifest.annotation_processors()?);
    Ok(dependencies)
}

/// Resolve the enabled features for each active workspace member.
pub(crate) fn resolve_features(
    workspace: &Workspace,
    selected: &[usize],
    options: &FeatureOptions,
) -> Result<BTreeMap<String, MemberFeatures>> {
    let data = build_member_data(workspace)?;
    let mut states: Vec<MemberFeatures> = vec![MemberFeatures::default(); workspace.members.len()];
    let mut active = vec![false; workspace.members.len()];
    for &index in selected {
        active[index] = true;
    }

    if options.all_features {
        for &index in selected {
            states[index]
                .enabled
                .extend(data[index].features.keys().cloned());
        }
    } else if !options.no_default_features {
        for &index in selected {
            if data[index].has_feature("default") {
                states[index].enabled.insert("default".to_owned());
            }
        }
    }

    for token in feature_tokens(&options.features) {
        if let Some((package, feature)) = token.split_once('/') {
            let Some(index) = workspace.member_index_by_name(package) else {
                bail!(
                    "package `{package}` in feature `{token}` did not match any package in workspace `{}`",
                    workspace.root.display()
                );
            };
            if !data[index].has_feature(feature) {
                bail!("package `{package}` does not have feature `{feature}`");
            }
            active[index] = true;
            states[index].enabled.insert(feature.to_owned());
            continue;
        }

        let mut matched = false;
        for &index in selected {
            if data[index].has_feature(&token) {
                states[index].enabled.insert(token.clone());
                matched = true;
            }
        }
        if !matched {
            if let [index] = selected {
                bail!(
                    "package `{}` does not have feature `{token}`",
                    workspace.members[*index].manifest.package.name
                );
            }
            bail!("none of the selected packages contains feature `{token}`");
        }
    }

    propagate_features(workspace, &data, &mut active, &mut states)?;

    let mut result = BTreeMap::new();
    for (index, member) in workspace.members.iter().enumerate() {
        result.insert(member.manifest.package.name.clone(), states[index].clone());
    }
    Ok(result)
}

fn feature_tokens(raw: &[String]) -> Vec<String> {
    let mut tokens = Vec::new();
    for value in raw {
        for token in value.split([',', ' ', '\t', '\n', '\r']) {
            let token = token.trim();
            if !token.is_empty() && !tokens.iter().any(|existing| existing == token) {
                tokens.push(token.to_owned());
            }
        }
    }
    tokens
}

fn build_member_data(workspace: &Workspace) -> Result<Vec<MemberFeatureData>> {
    let mut data = Vec::with_capacity(workspace.members.len());
    for member in &workspace.members {
        let features = effective_features(&member.manifest)?;
        let mut deps = Vec::new();
        for dependency in all_dependencies(&member.manifest)? {
            let target = resolve_dependency_member(workspace, &member.root, &dependency)
                .with_context(|| {
                    format!(
                        "failed to resolve dependency `{}` for workspace member `{}`",
                        dependency.key, member.manifest.package.name
                    )
                })?;
            deps.push(DependencyEdge {
                key: dependency.key,
                optional: dependency.optional,
                target,
                features: dependency.features,
                default_features: dependency.default_features,
            });
        }
        data.push(MemberFeatureData { features, deps });
    }
    Ok(data)
}

fn resolve_dependency_member(
    workspace: &Workspace,
    project_root: &Path,
    dependency: &NormalizedDependency,
) -> Result<Option<usize>> {
    let Some(path) = &dependency.path else {
        return Ok(None);
    };
    let candidate = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        project_root.join(path)
    };
    let canonical = candidate
        .canonicalize()
        .with_context(|| format!("path dependency `{path}` does not exist"))?;
    let directory = if canonical.is_file() {
        canonical
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(canonical)
    } else {
        canonical
    };
    workspace
        .members
        .iter()
        .position(|member| member.root == directory)
        .map(Some)
        .ok_or_else(|| {
            anyhow::anyhow!("path dependency `{path}` does not point to a workspace member")
        })
}

fn propagate_features(
    workspace: &Workspace,
    data: &[MemberFeatureData],
    active: &mut [bool],
    states: &mut [MemberFeatures],
) -> Result<()> {
    loop {
        let mut changed = false;
        for index in 0..workspace.members.len() {
            if !active[index] {
                continue;
            }
            let enabled_features: Vec<String> = states[index].enabled.iter().cloned().collect();
            for feature in enabled_features {
                let Some(entries) = data[index].features.get(&feature) else {
                    continue;
                };
                for entry in entries.clone() {
                    changed |=
                        expand_feature_entry(workspace, data, active, states, index, &entry)?;
                }
            }
            let edges = data[index].deps.clone();
            for edge in edges {
                if edge.optional && !states[index].optional_dependencies.contains(&edge.key) {
                    continue;
                }
                let Some(target) = edge.target else {
                    continue;
                };
                if !active[target] {
                    active[target] = true;
                    changed = true;
                }
                if edge.default_features && data[target].has_feature("default") {
                    changed |= enable_feature(workspace, data, active, states, target, "default")?;
                }
                for feature in &edge.features {
                    changed |= enable_feature(workspace, data, active, states, target, feature)?;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Ok(())
}

fn expand_feature_entry(
    workspace: &Workspace,
    data: &[MemberFeatureData],
    active: &mut [bool],
    states: &mut [MemberFeatures],
    index: usize,
    entry: &str,
) -> Result<bool> {
    if let Some(dep_key) = entry.strip_prefix("dep:") {
        return Ok(states[index]
            .optional_dependencies
            .insert(dep_key.to_owned()));
    }
    if let Some((dependency, dependency_feature)) = entry.split_once('/') {
        let (dep_key, weak) = dependency
            .strip_suffix('?')
            .map_or((dependency, false), |stripped| (stripped, true));
        let optional = data[index].dependency_is_optional(dep_key);
        let mut changed = false;
        if !weak && optional {
            changed |= states[index]
                .optional_dependencies
                .insert(dep_key.to_owned());
        }
        let dependency_enabled = !optional || states[index].optional_dependencies.contains(dep_key);
        if dependency_enabled {
            for edge in &data[index].deps {
                if edge.key == dep_key
                    && let Some(target) = edge.target
                {
                    changed |= enable_feature(
                        workspace,
                        data,
                        active,
                        states,
                        target,
                        dependency_feature,
                    )?;
                }
            }
        }
        return Ok(changed);
    }
    Ok(states[index].enabled.insert(entry.to_owned()))
}

fn enable_feature(
    workspace: &Workspace,
    data: &[MemberFeatureData],
    active: &mut [bool],
    states: &mut [MemberFeatures],
    index: usize,
    feature: &str,
) -> Result<bool> {
    if !data[index].has_feature(feature) {
        bail!(
            "package `{}` does not have feature `{feature}`",
            workspace.members[index].manifest.package.name
        );
    }
    if !active[index] {
        active[index] = true;
    }
    Ok(states[index].enabled.insert(feature.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn builds_effective_feature_map_and_validates_references() {
        let manifest: Manifest = toml::from_str(
            r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
plain = { group = "com.example", artifact = "plain", version = "1.0" }
opt = { group = "com.example", artifact = "opt", version = "1.0", optional = true }
hidden = { group = "com.example", artifact = "hidden", version = "1.0", optional = true }

[features]
default = ["extra"]
extra = ["alias", "dep:hidden"]
alias = ["opt"]
"#,
        )
        .unwrap();
        let features = effective_features(&manifest).unwrap();
        assert_eq!(features["default"], vec!["extra"]);
        assert_eq!(features["extra"], vec!["alias", "dep:hidden"]);
        assert_eq!(features["alias"], vec!["opt"]);
        assert_eq!(features["opt"], vec!["dep:opt"]);
        assert!(!features.contains_key("hidden"));
        assert!(!features.contains_key("plain"));
    }

    #[test]
    fn rejects_invalid_feature_references() {
        let missing: Manifest = toml::from_str(
            r#"
[package]
name = "demo"
version = "0.1.0"

[features]
default = ["nope"]
"#,
        )
        .unwrap();
        let error = effective_features(&missing).unwrap_err().to_string();
        assert!(error.contains("not a feature"), "{error}");

        let non_optional: Manifest = toml::from_str(
            r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
plain = { group = "com.example", artifact = "plain", version = "1.0" }

[features]
default = ["dep:plain"]
"#,
        )
        .unwrap();
        let error = effective_features(&non_optional).unwrap_err().to_string();
        assert!(error.contains("not an optional dependency"), "{error}");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn propagates_features_across_workspace_dependencies() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        write_file(
            &root.join("Sprocket.toml"),
            r#"
[workspace]
members = ["app", "lib", "opt"]
"#,
        );
        write_file(
            &root.join("app/Sprocket.toml"),
            r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
lib = { path = "../lib", default-features = false }
opt = { path = "../opt", optional = true }

[features]
default = ["extra"]
extra = ["lib/b", "dep:opt"]
"#,
        );
        write_file(
            &root.join("lib/Sprocket.toml"),
            r#"
[package]
name = "lib"
version = "0.1.0"

[features]
default = ["a"]
a = []
b = []
"#,
        );
        write_file(
            &root.join("opt/Sprocket.toml"),
            r#"
[package]
name = "opt"
version = "0.1.0"

[features]
default = ["d"]
d = []
"#,
        );
        let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
        let app = workspace.member_index_by_name("app").unwrap();
        let lib = workspace.member_index_by_name("lib").unwrap();
        let opt = workspace.member_index_by_name("opt").unwrap();

        let features = resolve_features(&workspace, &[app], &FeatureOptions::default()).unwrap();
        assert!(features["app"].enabled.contains("default"));
        assert!(features["app"].enabled.contains("extra"));
        assert!(features["app"].optional_dependencies.contains("opt"));
        assert_eq!(features["lib"].names(), vec!["b"]);
        assert_eq!(features["opt"].names(), vec!["d", "default"]);

        let no_default = resolve_features(
            &workspace,
            &[app],
            &FeatureOptions {
                no_default_features: true,
                ..FeatureOptions::default()
            },
        )
        .unwrap();
        assert!(no_default["app"].enabled.is_empty());
        assert!(!no_default["app"].optional_dependencies.contains("opt"));
        assert!(no_default["lib"].enabled.is_empty());
        assert!(no_default["opt"].enabled.is_empty());

        let selection = resolve_features(
            &workspace,
            &[app],
            &FeatureOptions {
                features: vec!["extra".to_owned()],
                no_default_features: true,
                ..FeatureOptions::default()
            },
        )
        .unwrap();
        assert_eq!(selection["app"].names(), vec!["extra"]);
        assert!(selection["app"].optional_dependencies.contains("opt"));
        assert_eq!(selection["lib"].names(), vec!["b"]);

        let targeted = resolve_features(
            &workspace,
            &[app],
            &FeatureOptions {
                features: vec!["lib/a".to_owned()],
                no_default_features: true,
                ..FeatureOptions::default()
            },
        )
        .unwrap();
        assert_eq!(targeted["lib"].names(), vec!["a"]);
        assert!(targeted["app"].enabled.is_empty());

        let all = resolve_features(
            &workspace,
            &[app, lib, opt],
            &FeatureOptions {
                all_features: true,
                ..FeatureOptions::default()
            },
        )
        .unwrap();
        assert!(all["app"].optional_dependencies.contains("opt"));
        assert_eq!(all["lib"].names(), vec!["a", "b", "default"]);
        assert_eq!(all["opt"].names(), vec!["d", "default"]);

        let error = resolve_features(
            &workspace,
            &[app],
            &FeatureOptions {
                features: vec!["missing".to_owned()],
                ..FeatureOptions::default()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("does not have feature `missing`"), "{error}");
    }
}
