use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

fn source_sidecar_path(path: &Path) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_os_string();
    name.push(".source");
    PathBuf::from(name)
}

pub(super) fn read_sidecar(path: &Path) -> Option<String> {
    std::fs::read_to_string(source_sidecar_path(path))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub(super) fn write_sidecar(path: &Path, repository: &str) -> Result<()> {
    std::fs::write(source_sidecar_path(path), repository)
        .with_context(|| format!("failed to write cache metadata for `{}`", path.display()))
}

pub(super) fn maven_local_repository() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SPROCKET_MAVEN_LOCAL_REPO") {
        let path = PathBuf::from(path);
        return path.is_dir().then_some(path);
    }
    dirs::home_dir()
        .map(|home| home.join(".m2/repository"))
        .filter(|path| path.is_dir())
}

pub(super) fn copy_local_artifact(
    local: &Path,
    cached_path: &Path,
    repository: &str,
) -> Result<()> {
    if let Some(parent) = cached_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory `{}`", parent.display()))?;
    }
    std::fs::copy(local, cached_path)
        .with_context(|| format!("failed to copy `{}` into cache", local.display()))?;
    write_sidecar(cached_path, repository)
}

pub(super) fn sprocket_home() -> PathBuf {
    if let Some(home) = std::env::var_os("SPROCKET_HOME") {
        return PathBuf::from(home);
    }
    dirs::home_dir().map_or_else(|| PathBuf::from(".sprocket"), |home| home.join(".sprocket"))
}
