use std::path::Path;

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use super::{BuildScriptOutput, BuildScriptResult, BuildScriptState, STATE_VERSION};

pub(super) fn load_cached(
    state_path: &Path,
    script_hash: &str,
    context_key: &str,
) -> Result<Option<BuildScriptResult>> {
    if !state_path.is_file() {
        return Ok(None);
    }
    let Ok(serialized) = std::fs::read_to_string(state_path) else {
        return Ok(None);
    };
    let Ok(state) = serde_json::from_str::<BuildScriptState>(&serialized) else {
        return Ok(None);
    };
    if state.version != STATE_VERSION
        || state.script_hash != script_hash
        || state.context_key != context_key
    {
        return Ok(None);
    }
    for (path, expected) in &state.input_hashes {
        if &hash_input_path(path)? != expected {
            return Ok(None);
        }
    }
    if !output_paths_exist(&state.output) {
        return Ok(None);
    }
    Ok(Some(BuildScriptResult {
        output: state.output,
        fingerprint: hash_bytes(serialized.as_bytes()),
    }))
}

fn output_paths_exist(output: &BuildScriptOutput) -> bool {
    output.source_dirs.iter().all(|path| path.is_dir())
        && output.resource_dirs.iter().all(|path| path.is_dir())
        && output.classpath.iter().all(|path| path.exists())
        && output.embed_jars.iter().all(|path| path.is_file())
}

pub(super) fn context_key(
    language: &str,
    script_path: &Path,
    name: &str,
    version: &str,
    profile: &str,
    features: &[String],
) -> String {
    let script_path = script_path.to_string_lossy();
    let mut hasher = Sha256::new();
    hasher.update(b"sprocket-build-script-context-v2\0");
    for part in [language, script_path.as_ref(), name, version, profile] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    for feature in features {
        hasher.update((feature.len() as u64).to_le_bytes());
        hasher.update(feature.as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub(super) fn hash_input_path(path: &Path) -> Result<String> {
    if !path.exists() {
        return Ok("missing".to_owned());
    }
    let mut hasher = Sha256::new();
    hasher.update(b"sprocket-build-script-input-v1\0");
    if path.is_file() {
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read build script input `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    } else if path.is_dir() {
        for entry in WalkDir::new(path).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| {
                format!("failed to walk build script input `{}`", path.display())
            })?;
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(path)
                .unwrap_or_else(|_| entry.path())
                .to_string_lossy()
                .replace('\\', "/");
            hasher.update((relative.len() as u64).to_le_bytes());
            hasher.update(relative.as_bytes());
            let bytes = std::fs::read(entry.path()).with_context(|| {
                format!(
                    "failed to read build script input `{}`",
                    entry.path().display()
                )
            })?;
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
    } else {
        hasher.update(b"other");
    }
    Ok(hex::encode(hasher.finalize()))
}

pub(super) fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
