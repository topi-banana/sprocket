use std::collections::BTreeMap;
use std::io::Write;

use anyhow::{Result, bail};
use serde_json::json;

use crate::build::{Project, ResolveFlags, resolve_workspace_project};
use crate::features::effective_features;
use crate::manifest::NormalizedDependency;
use crate::resolver::Resolution;
use crate::workspace::Workspace;

use super::Context;
use super::args::MetadataArgs;
use super::metadata_json::{
    dependency_json, dependency_json_full, external_package_json, member_package_json, node_json,
    package_id,
};

pub(super) fn run(context: Context<'_>, args: &MetadataArgs) -> Result<()> {
    if args.format_version != 1 {
        bail!(
            "unsupported metadata format version {} (only version 1 is supported)",
            args.format_version
        );
    }
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let feature_options = args.feature_args.options();
    let selected = workspace.select_members(&[], false)?;
    let resolution = if args.no_deps {
        None
    } else {
        Some(resolve_workspace_project(
            &workspace,
            ResolveFlags {
                offline: context.offline,
                locked: context.locked,
                update: false,
            },
            &feature_options,
            &selected,
            context.ui,
            true,
        )?)
    };

    let id_by_name = build_package_ids(&workspace, resolution.as_ref());
    let workspace_member_ids: Vec<String> = workspace
        .members
        .iter()
        .map(|member| {
            id_by_name
                .get(&member.manifest.package.name)
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let default_member_ids: Vec<String> = workspace
        .default_members
        .iter()
        .filter_map(|index| workspace_member_ids.get(*index).cloned())
        .collect();

    let mut packages = Vec::new();
    let mut nodes = Vec::new();
    for member in &workspace.members {
        let name = &member.manifest.package.name;
        let id = id_by_name.get(name).cloned().unwrap_or_default();
        let dependencies = root_dependencies(member, &workspace, resolution.as_ref())?;
        let features = effective_features(&member.manifest)?;
        packages.push(member_package_json(member, &id, &dependencies, &features));
        if let Some(resolution) = &resolution {
            let dependencies = resolution
                .lockfile
                .packages
                .iter()
                .find(|package| package.is_root() && package.name == *name)
                .map(|package| package.dependencies.clone())
                .unwrap_or_default();
            let enabled = resolution.enabled_features(name);
            nodes.push(node_json(&id, &dependencies, &id_by_name, &enabled));
        }
    }

    if let Some(resolution) = &resolution {
        for package in &resolution.lockfile.packages {
            if package.is_root() {
                continue;
            }
            let id = id_by_name.get(&package.name).cloned().unwrap_or_default();
            packages.push(external_package_json(package, &id));
            nodes.push(node_json(&id, &package.dependencies, &id_by_name, &[]));
        }
    }

    let root_id = if workspace.members.len() == 1 {
        workspace_member_ids.first().cloned()
    } else {
        None
    };
    let payload = json!({
        "packages": packages,
        "workspace_members": workspace_member_ids,
        "workspace_default_members": default_member_ids,
        "resolve": resolution.map(|_| json!({
            "nodes": nodes,
            "root": root_id,
        })),
        "target_directory": workspace.target_dir.display().to_string(),
        "version": 1,
        "workspace_root": workspace.root.display().to_string(),
        "metadata": null,
    });
    let serialized = serde_json::to_string_pretty(&payload)?;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{serialized}")?;
    Ok(())
}

fn build_package_ids(
    workspace: &Workspace,
    resolution: Option<&Resolution>,
) -> BTreeMap<String, String> {
    let mut id_by_name = BTreeMap::new();
    for member in &workspace.members {
        id_by_name.insert(
            member.manifest.package.name.clone(),
            package_id(
                &member.manifest.package.name,
                &member.manifest.package.version,
                None,
                &member.root,
            ),
        );
    }
    if let Some(resolution) = resolution {
        for package in &resolution.lockfile.packages {
            if package.is_root() {
                continue;
            }
            id_by_name.insert(
                package.name.clone(),
                package_id(
                    &package.name,
                    &package.version,
                    package.source.as_deref(),
                    &workspace.root,
                ),
            );
        }
    }
    id_by_name
}

struct ManifestDependencyInfo {
    group: String,
    artifact: String,
    key: String,
    member: Option<String>,
    requirement: String,
    kind: Option<&'static str>,
    optional: bool,
    features: Vec<String>,
    default_features: bool,
}

impl ManifestDependencyInfo {
    fn matches(&self, name: &str) -> bool {
        name == format!("{}:{}", self.group, self.artifact)
            || name == self.key
            || self.member.as_deref() == Some(name)
    }
}

fn root_dependencies(
    member: &Project,
    workspace: &Workspace,
    resolution: Option<&Resolution>,
) -> Result<Vec<serde_json::Value>> {
    let infos = collect_manifest_dependency_info(member, workspace)?;
    if let Some(resolution) = resolution {
        let names = resolution
            .lockfile
            .packages
            .iter()
            .find(|package| package.is_root() && package.name == member.manifest.package.name)
            .map(|package| package.dependencies.clone())
            .unwrap_or_default();
        return Ok(names
            .iter()
            .map(|name| {
                infos.iter().find(|info| info.matches(name)).map_or_else(
                    || dependency_json(name, None, false, &[], false),
                    |info| {
                        dependency_json_full(
                            name,
                            &info.requirement,
                            info.kind,
                            info.optional,
                            &info.features,
                            info.default_features,
                        )
                    },
                )
            })
            .collect());
    }
    Ok(infos
        .iter()
        .map(|info| {
            dependency_json_full(
                &format!("{}:{}", info.group, info.artifact),
                &info.requirement,
                info.kind,
                info.optional,
                &info.features,
                info.default_features,
            )
        })
        .collect())
}

fn collect_manifest_dependency_info(
    member: &Project,
    workspace: &Workspace,
) -> Result<Vec<ManifestDependencyInfo>> {
    let sections: [(Option<&'static str>, Vec<NormalizedDependency>); 4] = [
        (None, member.manifest.main_dependencies()?),
        (Some("dev"), member.manifest.dev_dependencies()?),
        (Some("build"), member.manifest.build_dependencies()?),
        (Some("build"), member.manifest.annotation_processors()?),
    ];
    let mut result = Vec::new();
    for (kind, dependencies) in sections {
        for dependency in dependencies {
            let path_member = dependency
                .path
                .as_deref()
                .and_then(|path| workspace_member_for_path(workspace, &member.root, path));
            result.push(ManifestDependencyInfo {
                group: dependency.group,
                artifact: dependency.artifact,
                key: dependency.key,
                member: path_member,
                requirement: dependency.version.unwrap_or_else(|| "*".to_owned()),
                kind,
                optional: dependency.optional,
                features: dependency.features,
                default_features: dependency.default_features,
            });
        }
    }
    Ok(result)
}

fn workspace_member_for_path(
    workspace: &Workspace,
    project_root: &std::path::Path,
    path: &str,
) -> Option<String> {
    let candidate = if std::path::Path::new(path).is_absolute() {
        std::path::PathBuf::from(path)
    } else {
        project_root.join(path)
    };
    let canonical = candidate.canonicalize().ok()?;
    let directory = if canonical.is_file() {
        canonical.parent()?.to_path_buf()
    } else {
        canonical
    };
    workspace
        .members
        .iter()
        .find(|member| member.root == directory)
        .map(|member| member.manifest.package.name.clone())
}
