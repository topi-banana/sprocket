use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use crate::manifest::{CENTRAL_REPOSITORY, WorkspaceDefaults, WorkspaceSection, normalize_url};

use super::Workspace;
use super::defaults::compute_default_members;
use super::glob::wildcard_match;
use super::members::{collect_members, resolve_member_dirs};
use super::root::{
    RootInfo, read_toml_table, resolve_manifest_path, resolve_target_dir, root_info_from,
};

pub(super) fn discover(
    manifest_path: Option<&Path>,
    target_dir: Option<&Path>,
) -> Result<Workspace> {
    let cwd = std::env::current_dir().context("failed to determine current directory")?;
    let resolved_manifest = resolve_manifest_path(manifest_path, &cwd)?;
    let nearest_table = read_toml_table(&resolved_manifest)?;
    let nearest_dir = resolved_manifest
        .parent()
        .ok_or_else(|| {
            anyhow!(
                "manifest `{}` has no parent directory",
                resolved_manifest.display()
            )
        })?
        .to_path_buf();
    let root = locate_root(&resolved_manifest, &nearest_dir, &nearest_table)?;
    let root_is_workspace = root.workspace.is_some();
    let workspace_section = root.workspace.clone();
    let root_has_package = root.table.contains_key("package");
    let defaults = workspace_defaults(&root, workspace_section.as_ref());
    let target_dir = resolve_target_dir(&root.directory, target_dir);
    let lock_path = root.directory.join("Sprocket.lock");
    let mut members = collect_members(
        &root,
        workspace_section.as_ref(),
        root_has_package,
        defaults.as_ref(),
        &target_dir,
        root_is_workspace,
    )?;
    if members.is_empty() {
        bail!(
            "workspace `{}` contains no packages",
            root.manifest_path.display()
        );
    }
    validate_member_names(&members)?;
    let default_members = compute_default_members(
        &root.directory,
        workspace_section.as_ref(),
        root_has_package,
        &members,
    )?;
    let current_member =
        resolve_current_member(&root, &resolved_manifest, root_is_workspace, &members);
    let repositories = collect_repositories(&members)?;
    for member in &mut members {
        member.repositories.clone_from(&repositories);
    }

    Ok(Workspace {
        root: root.directory,
        manifest_path: root.manifest_path,
        target_dir,
        lock_path,
        members,
        default_members,
        current_member,
        has_workspace_manifest: root_is_workspace,
        repositories,
    })
}

fn locate_root(
    resolved_manifest: &Path,
    nearest_dir: &Path,
    nearest_table: &toml::Table,
) -> Result<RootInfo> {
    if nearest_table.contains_key("workspace") {
        return root_info_from(resolved_manifest);
    }
    let mut ancestor = nearest_dir.parent();
    while let Some(directory) = ancestor {
        let candidate = directory.join("Sprocket.toml");
        if candidate.is_file() {
            let table = read_toml_table(&candidate)?;
            if let Some(workspace_value) = table.get("workspace") {
                let section: WorkspaceSection =
                    workspace_value.clone().try_into().with_context(|| {
                        format!("failed to parse [workspace] in `{}`", candidate.display())
                    })?;
                let canonical_candidate = candidate.canonicalize().with_context(|| {
                    format!("failed to resolve manifest `{}`", candidate.display())
                })?;
                let canonical_dir = directory
                    .canonicalize()
                    .unwrap_or_else(|_| directory.to_path_buf());
                let member_dirs = resolve_member_dirs(&canonical_dir, &section)?;
                let in_members = member_dirs.iter().any(|dir| dir == nearest_dir);
                let relative = nearest_dir
                    .strip_prefix(&canonical_dir)
                    .map(|path| path.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let excluded = section
                    .exclude
                    .iter()
                    .any(|pattern| wildcard_match(pattern.trim_end_matches('/'), &relative));
                if in_members {
                    return Ok(RootInfo {
                        manifest_path: canonical_candidate,
                        directory: canonical_dir,
                        table,
                        workspace: Some(section),
                    });
                }
                if excluded {
                    break;
                }
                bail!(
                    "package at `{}` is not a member of workspace at `{}`\n\nhelp: add it to `workspace.members` or `workspace.exclude` in `{}`",
                    nearest_dir.display(),
                    canonical_dir.display(),
                    candidate.display()
                );
            }
        }
        ancestor = directory.parent();
    }
    root_info_from(resolved_manifest)
}

fn workspace_defaults(
    root: &RootInfo,
    section: Option<&WorkspaceSection>,
) -> Option<WorkspaceDefaults> {
    section.map(|section| WorkspaceDefaults {
        package: section.package.clone(),
        dependencies: section.dependencies.clone(),
        repositories: root.table.get("repositories").cloned(),
        root: root.directory.clone(),
    })
}

fn validate_member_names(members: &[crate::build::Project]) -> Result<()> {
    let mut names = HashSet::new();
    for member in members {
        let name = &member.manifest.package.name;
        if !names.insert(name.clone()) {
            bail!("two workspace members have the same package name `{name}`");
        }
    }
    Ok(())
}

fn resolve_current_member(
    root: &RootInfo,
    resolved_manifest: &Path,
    root_is_workspace: bool,
    members: &[crate::build::Project],
) -> Option<usize> {
    if resolved_manifest == root.manifest_path {
        if root_is_workspace { None } else { Some(0) }
    } else {
        members
            .iter()
            .position(|member| member.manifest_path == resolved_manifest)
    }
}

fn collect_repositories(members: &[crate::build::Project]) -> Result<Vec<String>> {
    let mut repositories = Vec::new();
    let mut seen_repositories = HashSet::new();
    for member in members {
        for url in member.manifest.repository_urls()? {
            if seen_repositories.insert(url.clone()) {
                repositories.push(url);
            }
        }
    }
    if repositories.is_empty() {
        repositories.push(normalize_url(CENTRAL_REPOSITORY));
    }
    Ok(repositories)
}
