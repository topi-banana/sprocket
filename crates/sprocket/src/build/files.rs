use std::collections::BTreeMap;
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

pub(super) fn merge_resources(
    base: &[(PathBuf, PathBuf)],
    extra_dirs: &[PathBuf],
) -> Result<Vec<(PathBuf, PathBuf)>> {
    if extra_dirs.is_empty() {
        return Ok(base.to_vec());
    }
    let mut resources: BTreeMap<PathBuf, PathBuf> = base
        .iter()
        .map(|(source, relative)| (relative.clone(), source.clone()))
        .collect();
    for dir in extra_dirs {
        for (source, relative) in collect_resource_files(std::slice::from_ref(dir))? {
            resources.insert(relative, source);
        }
    }
    Ok(resources
        .into_iter()
        .map(|(relative, source)| (source, relative))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::merge_resources;
    use std::path::PathBuf;

    #[test]
    fn generated_resource_dirs_override_base_resources() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let base = root.join("base");
        let generated = root.join("generated");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&generated).unwrap();
        std::fs::write(base.join("a.txt"), "base-a").unwrap();
        std::fs::write(base.join("b.txt"), "base-b").unwrap();
        std::fs::write(generated.join("b.txt"), "generated-b").unwrap();
        std::fs::write(generated.join("c.txt"), "generated-c").unwrap();

        let base_files = vec![
            (base.join("a.txt"), PathBuf::from("a.txt")),
            (base.join("b.txt"), PathBuf::from("b.txt")),
        ];
        let merged = merge_resources(&base_files, &[generated]).unwrap();
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].1, PathBuf::from("a.txt"));
        assert_eq!(merged[1].0, root.join("generated/b.txt"));
        assert_eq!(merged[2].1, PathBuf::from("c.txt"));
    }
}
