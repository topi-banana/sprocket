use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use walkdir::WalkDir;

use crate::build::Project;
use crate::manifest::{Manifest, WorkspaceDefaults, WorkspaceSection};

use super::glob::wildcard_match;
use super::root::RootInfo;

pub(super) fn collect_members(
    root: &RootInfo,
    workspace_section: Option<&WorkspaceSection>,
    root_has_package: bool,
    defaults: Option<&WorkspaceDefaults>,
    target_dir: &Path,
    root_is_workspace: bool,
) -> Result<Vec<Project>> {
    let mut members: Vec<Project> = Vec::new();
    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();

    if root_has_package {
        let manifest = Manifest::load_with_workspace(&root.manifest_path, defaults)?;
        members.push(Project::new_member(
            root.directory.clone(),
            root.manifest_path.clone(),
            manifest,
            target_dir.to_path_buf(),
            root_is_workspace,
        ));
        seen_dirs.insert(root.directory.clone());
    }

    if let Some(section) = workspace_section {
        for member_dir in resolve_member_dirs(&root.directory, section)? {
            if !seen_dirs.insert(member_dir.clone()) {
                continue;
            }
            let member_manifest = member_dir.join("Sprocket.toml");
            if !member_manifest.is_file() {
                bail!(
                    "workspace member `{}` does not contain a `Sprocket.toml`",
                    member_dir.display()
                );
            }
            let member_manifest = member_manifest.canonicalize().with_context(|| {
                format!("failed to resolve manifest `{}`", member_manifest.display())
            })?;
            let manifest = Manifest::load_with_workspace(&member_manifest, defaults)?;
            members.push(Project::new_member(
                member_dir,
                member_manifest,
                manifest,
                target_dir.to_path_buf(),
                root_is_workspace,
            ));
        }
    } else if !root_has_package {
        bail!(
            "`{}` is missing a [package] section",
            root.manifest_path.display()
        );
    }
    Ok(members)
}

pub(super) fn resolve_member_dirs(root: &Path, section: &WorkspaceSection) -> Result<Vec<PathBuf>> {
    let mut directories = Vec::new();
    let mut seen = HashSet::new();
    for pattern in &section.members {
        let matched = expand_member_pattern(root, pattern)?;
        if matched.is_empty() {
            bail!("workspace member pattern `{pattern}` did not match any directories");
        }
        for directory in matched {
            let canonical = directory.canonicalize().with_context(|| {
                format!(
                    "failed to resolve workspace member `{}`",
                    directory.display()
                )
            })?;
            let relative = canonical.strip_prefix(root).map_or_else(
                |_| canonical.to_string_lossy().replace('\\', "/"),
                |path| path.to_string_lossy().replace('\\', "/"),
            );
            let excluded = section
                .exclude
                .iter()
                .any(|exclude| wildcard_match(exclude.trim_end_matches('/'), &relative));
            if excluded {
                continue;
            }
            if seen.insert(canonical.clone()) {
                directories.push(canonical);
            }
        }
    }
    Ok(directories)
}

pub(super) fn expand_member_pattern(root: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
    let normalized = pattern.trim().replace('\\', "/");
    let normalized = normalized.trim_start_matches("./").trim_end_matches('/');
    if normalized.is_empty() || normalized == "." {
        return Ok(vec![root.to_path_buf()]);
    }
    if !normalized.contains(['*', '?']) {
        let path = root.join(normalized);
        return Ok(if path.is_dir() {
            vec![path]
        } else {
            Vec::new()
        });
    }
    let prefix_segments: Vec<&str> = normalized
        .split('/')
        .take_while(|segment| !segment.contains(['*', '?']))
        .collect();
    let base = prefix_segments
        .iter()
        .fold(root.to_path_buf(), |path, segment| path.join(segment));
    if !base.is_dir() {
        return Ok(Vec::new());
    }
    let mut matches = Vec::new();
    for entry in WalkDir::new(&base)
        .follow_links(false)
        .min_depth(0)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !matches!(name.as_ref(), "target" | ".git" | ".sprocket") || entry.depth() == 0
        })
    {
        let entry = entry
            .with_context(|| format!("failed to walk workspace member pattern `{pattern}`"))?;
        if !entry.file_type().is_dir() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .unwrap_or_else(|_| entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        if wildcard_match(normalized, &relative) {
            matches.push(entry.path().to_path_buf());
        }
    }
    matches.sort();
    Ok(matches)
}
