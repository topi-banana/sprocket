use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::manifest::NormalizedDependency;
use crate::workspace::Workspace;

use super::effective::{all_dependencies, effective_features};
use super::{DependencyEdge, FeatureOptions, MemberFeatureData, MemberFeatures, propagate};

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

    propagate::propagate_features(workspace, &data, &mut active, &mut states)?;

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
