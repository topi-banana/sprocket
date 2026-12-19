use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use walkdir::WalkDir;

pub(super) fn collect_files(roots: &[PathBuf], extensions: &[&str]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        if root.is_file() {
            if has_extension(root, extensions) {
                files.push(root.clone());
            }
            continue;
        }
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", root.display()))?;
            if entry.file_type().is_file() && has_extension(entry.path(), extensions) {
                files.push(entry.path().to_path_buf());
            }
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

pub(super) fn collect_resource_files(roots: &[PathBuf]) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut files = Vec::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        if root.is_file() {
            let name = root
                .file_name()
                .map_or_else(|| PathBuf::from("resource"), PathBuf::from);
            files.push((root.clone(), name));
            continue;
        }
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", root.display()))?;
            if entry.file_type().is_file() {
                let relative = entry.path().strip_prefix(root).map_or_else(
                    |_| {
                        entry
                            .path()
                            .file_name()
                            .map(PathBuf::from)
                            .unwrap_or_default()
                    },
                    Path::to_path_buf,
                );
                files.push((entry.path().to_path_buf(), relative));
            }
        }
    }
    files.sort_by(|left, right| left.1.cmp(&right.1));
    Ok(files)
}

pub(super) fn copy_resources(resources: &[(PathBuf, PathBuf)], output_dir: &Path) -> Result<()> {
    for (source, relative) in resources {
        let destination = output_dir.join(relative);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create resource directory `{}`", parent.display())
            })?;
        }
        std::fs::copy(source, &destination).with_context(|| {
            format!(
                "failed to copy resource `{}` to `{}`",
                source.display(),
                destination.display()
            )
        })?;
    }
    Ok(())
}
