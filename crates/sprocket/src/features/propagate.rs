use anyhow::{Result, bail};

use crate::workspace::Workspace;

use super::{MemberFeatureData, MemberFeatures};

pub(super) fn propagate_features(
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
