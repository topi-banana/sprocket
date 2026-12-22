use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use sha2::{Digest, Sha256};

use crate::classpath::ClasspathEntry;
use crate::repository::sha256_file;
use crate::resolver::Resolution;

use super::super::build::{Project, hash_path_content};

#[allow(clippy::too_many_arguments)]
pub(super) fn compute_test_fingerprint(
    project: &Project,
    resolution: &Resolution,
    test_entries: &[ClasspathEntry],
    main_jar: &Path,
    test_sources: &[PathBuf],
    test_resources: &[(PathBuf, PathBuf)],
    release: Option<&str>,
    encoding: &str,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<String> {
    let mut hasher = Sha256::new();
    hash_str(&mut hasher, "sprocket-test-fingerprint-v1");
    hash_str(&mut hasher, &project.manifest.package.name);
    hash_str(&mut hasher, &project.manifest.package.version);
    for feature in resolution.enabled_features(&project.manifest.package.name) {
        hash_str(&mut hasher, "feature");
        hash_str(&mut hasher, &feature);
    }
    hash_str(&mut hasher, release.unwrap_or(""));
    hash_str(&mut hasher, encoding);
    if main_jar.is_file() {
        let checksum = sha256_file(main_jar)?;
        hash_str(&mut hasher, &checksum);
    }
    for entry in test_entries {
        hash_str(&mut hasher, "entry");
        hash_str(&mut hasher, &entry.group);
        hash_str(&mut hasher, &entry.artifact);
        hash_str(&mut hasher, &entry.version);
        hash_str(&mut hasher, entry.classifier.as_deref().unwrap_or(""));
        hash_str(&mut hasher, &entry.kind);
        if let Some(member) = &entry.workspace_member {
            hash_str(&mut hasher, "workspace");
            hash_str(&mut hasher, member);
            if let Some(path) = workspace_artifacts.get(member) {
                hash_str(&mut hasher, &path.to_string_lossy());
                hash_path_content(&mut hasher, path)?;
            }
        } else if let Some(package) = resolution
            .lockfile
            .find(&format!("{}:{}", entry.group, entry.artifact))
        {
            hash_str(&mut hasher, package.checksum.as_deref().unwrap_or(""));
        }
    }
    for (path, relative) in test_resources {
        hash_str(&mut hasher, "resource");
        hash_str(&mut hasher, &relative.to_string_lossy());
        let bytes = std::fs::read(path)?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    for path in test_sources {
        hash_str(&mut hasher, "source");
        let relative = path.strip_prefix(&project.root).unwrap_or(path);
        hash_str(&mut hasher, &relative.to_string_lossy());
        let bytes = std::fs::read(path)?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn hash_str(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}
