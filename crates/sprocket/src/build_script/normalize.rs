use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::BuildScriptOutput;

pub(super) fn normalize_output(
    root: &Path,
    mut output: BuildScriptOutput,
) -> Result<BuildScriptOutput> {
    output.source_dirs = normalize_dirs(root, output.source_dirs, "source directory")?;
    output.resource_dirs = normalize_dirs(root, output.resource_dirs, "resource directory")?;
    output.classpath = normalize_classpath(root, output.classpath)?;
    output.embed_jars = normalize_files(root, output.embed_jars, "embedded jar")?;
    output.rerun_if_changed = dedup_paths(
        output
            .rerun_if_changed
            .into_iter()
            .map(|path| resolve_path(root, &path))
            .collect(),
    );
    for (key, value) in &output.manifest {
        if key.trim().is_empty() || key.contains([':', '\r', '\n']) {
            bail!("invalid manifest attribute name `{key}` from build script");
        }
        if value.contains(['\r', '\n']) {
            bail!("manifest attribute `{key}` from build script contains a newline");
        }
    }
    Ok(output)
}

fn normalize_dirs(root: &Path, paths: Vec<PathBuf>, kind: &str) -> Result<Vec<PathBuf>> {
    let paths = dedup_paths(
        paths
            .into_iter()
            .map(|path| resolve_path(root, &path))
            .collect(),
    );
    for path in &paths {
        if !path.is_dir() {
            bail!("build script reported missing {kind} `{}`", path.display());
        }
    }
    Ok(paths)
}

fn normalize_files(root: &Path, paths: Vec<PathBuf>, kind: &str) -> Result<Vec<PathBuf>> {
    let paths = dedup_paths(
        paths
            .into_iter()
            .map(|path| resolve_path(root, &path))
            .collect(),
    );
    for path in &paths {
        if !path.is_file() {
            bail!("build script reported missing {kind} `{}`", path.display());
        }
    }
    Ok(paths)
}

fn normalize_classpath(root: &Path, paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    let paths = dedup_paths(
        paths
            .into_iter()
            .map(|path| resolve_path(root, &path))
            .collect(),
    );
    for path in &paths {
        if !path.exists() {
            bail!(
                "build script reported missing classpath entry `{}`",
                path.display()
            );
        }
    }
    Ok(paths)
}

fn resolve_path(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

fn dedup_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut deduped = Vec::with_capacity(paths.len());
    for path in paths {
        if seen.insert(path.clone()) {
            deduped.push(path);
        }
    }
    deduped
}
