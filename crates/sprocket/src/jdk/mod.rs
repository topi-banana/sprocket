mod adoptium;
mod archive;
mod store;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::ui::Ui;

pub(crate) use store::{
    active_jdk, active_tool, list_installed, normalized_version, set_default,
    stored_default_version, uninstall,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct JdkMetadata {
    pub(crate) version: String,
    pub(crate) release: String,
    pub(crate) openjdk_version: String,
    pub(crate) vendor: String,
    pub(crate) source: String,
}

pub(crate) enum InstallOutcome {
    AlreadyInstalled,
    Installed(JdkMetadata),
}

pub(crate) fn install(spec: &str, force: bool, offline: bool, ui: Ui) -> Result<InstallOutcome> {
    let version = normalized_version(spec)?;
    if !force && store::is_installed(&version) {
        return Ok(InstallOutcome::AlreadyInstalled);
    }
    if offline {
        bail!(
            "cannot download JDK {version} while offline (`--offline` or `--frozen` was specified)"
        );
    }
    let release = adoptium::fetch_release(&version)?;
    let display_version = release
        .openjdk_version
        .clone()
        .unwrap_or_else(|| release.name.clone());
    ui.status(
        "Downloading",
        &format!("Temurin {display_version} (JDK {version})"),
    );
    let metadata = install_release(&version, &release, ui)?;
    Ok(InstallOutcome::Installed(metadata))
}

fn install_release(version: &str, release: &adoptium::Release, ui: Ui) -> Result<JdkMetadata> {
    let root = store::jdk_root();
    std::fs::create_dir_all(&root)
        .with_context(|| format!("failed to create `{}`", root.display()))?;
    let staging = TempDir::create(root.join(format!(".staging-{version}-{}", std::process::id())))?;
    let archive_path = staging.path().join(&release.archive_name);
    adoptium::download_archive(release, &archive_path, ui)?;
    let actual = crate::repository::sha256_file(&archive_path)?;
    if !actual.eq_ignore_ascii_case(&release.checksum) {
        bail!(
            "checksum mismatch for `{}`: expected `{}`, got `{actual}`",
            release.archive_name,
            release.checksum
        );
    }
    ui.status("Extracting", &release.archive_name);
    let extract_dir = staging.path().join("extract");
    std::fs::create_dir_all(&extract_dir)
        .with_context(|| format!("failed to create `{}`", extract_dir.display()))?;
    archive::extract(&archive_path, &extract_dir)?;
    let jdk_home = archive::locate_jdk_root(&extract_dir)?;
    let metadata = JdkMetadata {
        version: version.to_owned(),
        release: release.name.clone(),
        openjdk_version: release
            .openjdk_version
            .clone()
            .unwrap_or_else(|| release.name.clone()),
        vendor: "Eclipse Temurin".to_owned(),
        source: release.link.clone(),
    };
    store::write_metadata(&jdk_home, &metadata)?;
    let target = store::jdk_home(version);
    if target.exists() {
        std::fs::remove_dir_all(&target)
            .with_context(|| format!("failed to remove `{}`", target.display()))?;
    }
    std::fs::rename(&jdk_home, &target)
        .with_context(|| format!("failed to move JDK into `{}`", target.display()))?;
    Ok(metadata)
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create(path: PathBuf) -> Result<Self> {
        if path.exists() {
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("failed to remove `{}`", path.display()))?;
        }
        std::fs::create_dir_all(&path)
            .with_context(|| format!("failed to create `{}`", path.display()))?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
