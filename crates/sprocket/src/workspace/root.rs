use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use crate::manifest::WorkspaceSection;

pub(super) struct RootInfo {
    pub(super) manifest_path: PathBuf,
    pub(super) directory: PathBuf,
    pub(super) table: toml::Table,
    pub(super) workspace: Option<WorkspaceSection>,
}

pub(super) fn root_info_from(manifest_path: &Path) -> Result<RootInfo> {
    let table = read_toml_table(manifest_path)?;
    let workspace = table
        .get("workspace")
        .cloned()
        .map(|value| -> Result<WorkspaceSection> {
            value.try_into().with_context(|| {
                format!(
                    "failed to parse [workspace] in `{}`",
                    manifest_path.display()
                )
            })
        })
        .transpose()?;
    let directory = manifest_path
        .parent()
        .ok_or_else(|| {
            anyhow!(
                "manifest `{}` has no parent directory",
                manifest_path.display()
            )
        })?
        .canonicalize()
        .with_context(|| format!("failed to resolve `{}`", manifest_path.display()))?;
    Ok(RootInfo {
        manifest_path: manifest_path.to_path_buf(),
        directory,
        table,
        workspace,
    })
}

pub(super) fn resolve_manifest_path(manifest_path: Option<&Path>, cwd: &Path) -> Result<PathBuf> {
    match manifest_path {
        Some(path) => {
            let path = if path.is_dir() || path.extension().is_none() {
                path.join("Sprocket.toml")
            } else {
                path.to_path_buf()
            };
            if !path.is_file() {
                bail!("manifest path `{}` does not exist", path.display());
            }
            path.canonicalize()
                .with_context(|| format!("failed to resolve manifest path `{}`", path.display()))
        }
        None => find_manifest(cwd),
    }
}

pub(super) fn read_toml_table(path: &Path) -> Result<toml::Table> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read manifest at `{}`", path.display()))?;
    let value: toml::Value = toml::from_str(&text)
        .with_context(|| format!("failed to parse manifest at `{}`", path.display()))?;
    match value {
        toml::Value::Table(table) => Ok(table),
        _ => bail!("manifest at `{}` must be a TOML table", path.display()),
    }
}

pub(super) fn resolve_target_dir(root: &Path, cli_target: Option<&Path>) -> PathBuf {
    let configured = cli_target
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("SPROCKET_TARGET_DIR").map(PathBuf::from));
    match configured {
        Some(path) if path.is_absolute() => path,
        Some(path) => root.join(path),
        None => root.join("target"),
    }
}

fn find_manifest(cwd: &Path) -> Result<PathBuf> {
    let mut directory = cwd;
    loop {
        let candidate = directory.join("Sprocket.toml");
        if candidate.is_file() {
            return candidate
                .canonicalize()
                .with_context(|| format!("failed to resolve manifest `{}`", candidate.display()));
        }
        match directory.parent() {
            Some(parent) => directory = parent,
            None => {
                bail!(
                    "could not find `Sprocket.toml` in `{}` or any parent directory",
                    cwd.display()
                )
            }
        }
    }
}
