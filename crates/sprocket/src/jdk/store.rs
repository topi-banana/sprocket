use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::paths::sprocket_home;

use super::JdkMetadata;

const METADATA_FILE: &str = ".sprocket-jdk.json";
const DEFAULT_FILE: &str = "default";

#[derive(Debug, Clone)]
pub(crate) struct InstalledJdk {
    pub(crate) version: String,
    pub(crate) metadata: Option<JdkMetadata>,
    pub(crate) is_default: bool,
}

pub(crate) fn jdk_root() -> PathBuf {
    sprocket_home().join("jdk")
}

pub(crate) fn jdk_home(version: &str) -> PathBuf {
    jdk_root().join(version)
}

fn tool_file_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

pub(crate) fn normalized_version(spec: &str) -> Result<String> {
    let trimmed = spec.trim();
    let without_vendor = trimmed
        .strip_prefix("temurin-")
        .or_else(|| trimmed.strip_prefix("temurin@"))
        .unwrap_or(trimmed);
    let normalized = if without_vendor == "1.8" {
        "8"
    } else {
        without_vendor
    };
    let Ok(feature) = normalized.parse::<u32>() else {
        bail!("invalid JDK version `{spec}` (expected a major version such as `21`)");
    };
    if feature == 0 {
        bail!("invalid JDK version `{spec}` (expected a major version such as `21`)");
    }
    Ok(feature.to_string())
}

pub(crate) fn is_installed(version: &str) -> bool {
    let bin = jdk_home(version).join("bin");
    bin.join(tool_file_name("javac")).is_file() && bin.join(tool_file_name("java")).is_file()
}

pub(crate) fn active_tool(executable: &str) -> Option<PathBuf> {
    let version = active_version()?;
    let candidate = jdk_home(&version).join("bin").join(executable);
    candidate.is_file().then_some(candidate)
}

pub(crate) fn stored_default_version() -> Option<String> {
    let path = jdk_root().join(DEFAULT_FILE);
    let contents = std::fs::read_to_string(path).ok()?;
    let trimmed = contents.trim();
    if trimmed.is_empty() {
        return None;
    }
    normalized_version(trimmed).ok()
}

pub(crate) fn active_version() -> Option<String> {
    if let Some(value) = std::env::var_os("SPROCKET_JDK") {
        let text = value.to_string_lossy();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(normalized_version(trimmed).unwrap_or_else(|_| trimmed.to_owned()));
        }
    }
    stored_default_version()
}

pub(crate) fn set_default(spec: &str) -> Result<()> {
    let version = normalized_version(spec)?;
    if !is_installed(&version) {
        bail!("JDK {version} is not installed; run `sprocket jdk install {version}` first");
    }
    let root = jdk_root();
    std::fs::create_dir_all(&root)
        .with_context(|| format!("failed to create `{}`", root.display()))?;
    let path = root.join(DEFAULT_FILE);
    std::fs::write(&path, format!("{version}\n"))
        .with_context(|| format!("failed to write `{}`", path.display()))
}

pub(crate) fn uninstall(spec: &str) -> Result<bool> {
    let version = normalized_version(spec)?;
    let home = jdk_home(&version);
    if !is_installed(&version) && !home.exists() {
        bail!("JDK {version} is not installed");
    }
    let was_default = stored_default_version().as_deref() == Some(version.as_str());
    std::fs::remove_dir_all(&home)
        .with_context(|| format!("failed to remove `{}`", home.display()))?;
    if was_default {
        let path = jdk_root().join(DEFAULT_FILE);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to remove `{}`", path.display()));
            }
        }
    }
    Ok(was_default)
}

pub(crate) fn metadata_for(version: &str) -> Option<JdkMetadata> {
    read_metadata(&jdk_home(version))
}

fn read_metadata(directory: &Path) -> Option<JdkMetadata> {
    let contents = std::fs::read_to_string(directory.join(METADATA_FILE)).ok()?;
    serde_json::from_str(&contents).ok()
}

pub(crate) fn write_metadata(directory: &Path, metadata: &JdkMetadata) -> Result<()> {
    let mut contents =
        serde_json::to_string_pretty(metadata).context("failed to serialize JDK metadata")?;
    contents.push('\n');
    let path = directory.join(METADATA_FILE);
    std::fs::write(&path, contents).with_context(|| format!("failed to write `{}`", path.display()))
}

pub(crate) fn list_installed() -> Result<Vec<InstalledJdk>> {
    let root = jdk_root();
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let default = stored_default_version();
    let mut jdks = Vec::new();
    for entry in
        std::fs::read_dir(&root).with_context(|| format!("failed to read `{}`", root.display()))?
    {
        let entry = entry.with_context(|| format!("failed to read `{}`", root.display()))?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to inspect `{}`", entry.path().display()))?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') || !is_installed(name) {
            continue;
        }
        let metadata = read_metadata(&entry.path());
        let is_default = default.as_deref() == Some(name);
        jdks.push(InstalledJdk {
            version: name.to_owned(),
            metadata,
            is_default,
        });
    }
    jdks.sort_by_key(|jdk| jdk.version.parse::<u32>().unwrap_or(u32::MAX));
    Ok(jdks)
}

pub(crate) fn active_jdk() -> Result<InstalledJdk> {
    let Some(version) = active_version() else {
        bail!(
            "no default JDK is set; run `sprocket jdk install <version>` or `sprocket jdk default <version>`"
        );
    };
    if !is_installed(&version) {
        bail!("active JDK `{version}` is not installed; run `sprocket jdk install {version}`");
    }
    let metadata = metadata_for(&version);
    let is_default = stored_default_version().as_deref() == Some(version.as_str());
    Ok(InstalledJdk {
        version,
        metadata,
        is_default,
    })
}
