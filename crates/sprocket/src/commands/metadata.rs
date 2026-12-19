use std::collections::BTreeMap;
use std::io::Write;

use anyhow::{Result, bail};
use serde_json::json;

use crate::build::{Project, ResolveFlags, resolve_workspace_project};
use crate::resolver::Resolution;
use crate::workspace::Workspace;

use super::Context;
use super::args::MetadataArgs;
use super::metadata_json::{
    dependency_json, external_package_json, member_package_json, node_json, package_id,
};

pub(super) fn run(context: Context<'_>, args: &MetadataArgs) -> Result<()> {
    if args.format_version != 1 {
        bail!(
            "unsupported metadata format version {} (only version 1 is supported)",
            args.format_version
        );
    }
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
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
        let dependencies = root_dependencies(member, resolution.as_ref());
        packages.push(member_package_json(member, &id, &dependencies));
        if let Some(resolution) = &resolution {
            let dependencies = resolution
                .lockfile
                .packages
                .iter()
                .find(|package| package.is_root() && package.name == *name)
                .map(|package| package.dependencies.clone())
                .unwrap_or_default();
            nodes.push(node_json(&id, &dependencies, &id_by_name));
        }
    }

    if let Some(resolution) = &resolution {
        for package in &resolution.lockfile.packages {
            if package.is_root() {
                continue;
            }
            let id = id_by_name.get(&package.name).cloned().unwrap_or_default();
            packages.push(external_package_json(package, &id));
            nodes.push(node_json(&id, &package.dependencies, &id_by_name));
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

fn root_dependencies(member: &Project, resolution: Option<&Resolution>) -> Vec<serde_json::Value> {
    if let Some(resolution) = resolution {
        return resolution
            .lockfile
            .packages
            .iter()
            .find(|package| package.is_root() && package.name == member.manifest.package.name)
            .map(|package| {
                package
                    .dependencies
                    .iter()
                    .map(|dependency| dependency_json(dependency, None))
                    .collect()
            })
            .unwrap_or_default();
    }
    member
        .manifest
        .dependencies
        .keys()
        .map(|key| dependency_json(key, None))
        .chain(
            member
                .manifest
                .dev_dependencies
                .keys()
                .map(|key| dependency_json(key, Some("dev"))),
        )
        .chain(
            member
                .manifest
                .build_dependencies
                .keys()
                .map(|key| dependency_json(key, Some("build"))),
        )
        .collect()
}
