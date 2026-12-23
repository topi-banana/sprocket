use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use walkdir::WalkDir;

use crate::workspace::Workspace;

use super::Context;

pub(super) fn collect_java_files(context: Context<'_>, paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if !paths.is_empty() {
        return collect_from_roots(paths);
    }
    if let Ok(workspace) = Workspace::discover(context.manifest_path, context.target_dir) {
        let mut roots = Vec::new();
        for member in &workspace.members {
            roots.extend(member.manifest.main_source_roots(&member.root));
            roots.extend(member.manifest.test_source_roots(&member.root));
        }
        roots.sort();
        roots.dedup();
        let files = collect_from_roots(&roots)?;
        if !files.is_empty() {
            return Ok(files);
        }
        return collect_from_roots(&[workspace.root]);
    }
    let current = std::env::current_dir().context("failed to determine current directory")?;
    collect_from_roots(&[current])
}

fn collect_from_roots(roots: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut files = BTreeSet::new();
    for root in roots {
        if root.is_file() {
            if has_java_extension(root) {
                files.insert(root.clone());
            }
            continue;
        }
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", root.display()))?;
            let path = entry.path();
            if entry.file_type().is_file()
                && has_java_extension(path)
                && !path.components().any(|component| {
                    component.as_os_str() == "target" || component.as_os_str() == ".git"
                })
            {
                files.insert(path.to_path_buf());
            }
        }
    }
    Ok(files.into_iter().collect())
}

fn has_java_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("java"))
}

pub(super) fn line_column(source: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(source.len());
    let mut line = 1u32;
    let mut column = 1u32;
    for (index, ch) in source.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}
