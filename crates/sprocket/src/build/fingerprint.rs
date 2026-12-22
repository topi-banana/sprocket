use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::classpath::ClasspathEntry;
use crate::resolver::Resolution;

use super::main_class::resolve_jar_main_class;
use super::project::Project;

pub(super) fn directory_has_entries(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_fingerprint(
    project: &Project,
    release_profile: bool,
    check_only: bool,
    resolution: &Resolution,
    compile_entries: &[ClasspathEntry],
    processor_entries: &[ClasspathEntry],
    source_files: &[PathBuf],
    resource_files: &[(PathBuf, PathBuf)],
    release: Option<&str>,
    encoding: &str,
    build_script_fingerprint: Option<&str>,
    extra_classpath: &[PathBuf],
    embed_jars: &[PathBuf],
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<String> {
    let mut hasher = Sha256::new();
    hash_part(&mut hasher, "sprocket-build-fingerprint-v1");
    hash_part(&mut hasher, if check_only { "check" } else { "compile" });
    hash_part(&mut hasher, if release_profile { "release" } else { "dev" });
    hash_part(&mut hasher, &project.manifest.package.name);
    hash_part(&mut hasher, &project.manifest.package.version);
    for feature in resolution.enabled_features(&project.manifest.package.name) {
        hash_part(&mut hasher, "feature");
        hash_part(&mut hasher, &feature);
    }
    hash_part(&mut hasher, project.manifest.lib_name());
    hash_part(
        &mut hasher,
        resolve_jar_main_class(project).as_deref().unwrap_or(""),
    );
    hash_part(&mut hasher, release.unwrap_or(""));
    hash_part(&mut hasher, encoding);
    hash_part(
        &mut hasher,
        if project.manifest.build.parameters.unwrap_or(true) {
            "parameters"
        } else {
            ""
        },
    );
    for arg in &project.manifest.build.javac_args {
        hash_part(&mut hasher, arg);
    }
    if let Some(build_script_fingerprint) = build_script_fingerprint {
        hash_part(&mut hasher, "build-script");
        hash_part(&mut hasher, build_script_fingerprint);
    }
    for path in extra_classpath {
        hash_part(&mut hasher, "extra-classpath");
        hash_part(&mut hasher, &path.to_string_lossy());
        hash_path_content(&mut hasher, path)?;
    }
    for path in embed_jars {
        hash_part(&mut hasher, "embed-jar");
        hash_part(&mut hasher, &path.to_string_lossy());
        hash_path_content(&mut hasher, path)?;
    }
    for entry in compile_entries {
        hash_part(&mut hasher, "compile");
        hash_entry(&mut hasher, entry, resolution, workspace_artifacts)?;
    }
    for entry in processor_entries {
        hash_part(&mut hasher, "processor");
        hash_entry(&mut hasher, entry, resolution, workspace_artifacts)?;
    }
    for (path, relative) in resource_files {
        hash_part(&mut hasher, "resource");
        hash_part(&mut hasher, &relative.to_string_lossy());
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read resource `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    for path in source_files {
        hash_part(&mut hasher, "source");
        let relative = path
            .strip_prefix(&project.root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        hash_part(&mut hasher, &relative);
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read source `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub(crate) fn hash_path_content(hasher: &mut Sha256, path: &Path) -> Result<()> {
    if path.is_file() {
        let bytes =
            std::fs::read(path).with_context(|| format!("failed to read `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    } else if path.is_dir() {
        for entry in WalkDir::new(path).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", path.display()))?;
            if entry.file_type().is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(path)
                    .unwrap_or_else(|_| entry.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                hash_part(hasher, &relative);
                let bytes = std::fs::read(entry.path())
                    .with_context(|| format!("failed to read `{}`", entry.path().display()))?;
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(&bytes);
            }
        }
    }
    Ok(())
}

fn hash_part(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}

fn hash_entry(
    hasher: &mut Sha256,
    entry: &ClasspathEntry,
    resolution: &Resolution,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<()> {
    hash_part(hasher, &entry.group);
    hash_part(hasher, &entry.artifact);
    hash_part(hasher, &entry.version);
    hash_part(hasher, &entry.kind);
    hash_part(hasher, entry.classifier.as_deref().unwrap_or(""));
    if let Some(member) = &entry.workspace_member {
        hash_part(hasher, "workspace");
        hash_part(hasher, member);
        if let Some(path) = workspace_artifacts.get(member) {
            hash_part(hasher, &path.to_string_lossy());
            hash_path_content(hasher, path)?;
        }
    } else if let Some(package) = resolution
        .lockfile
        .find(&format!("{}:{}", entry.group, entry.artifact))
    {
        hash_part(hasher, package.checksum.as_deref().unwrap_or(""));
    }
    Ok(())
}
