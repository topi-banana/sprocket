mod engine;
mod output;
mod rhai_engine;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::build::Project;
use crate::paths::sprocket_home;
use crate::ui::Ui;

use engine::{BuildScriptEngine, BuildScriptRequest};
use rhai_engine::RhaiBuildScriptEngine;

pub(crate) use output::BuildScriptOutput;

const STATE_VERSION: u32 = 2;
const OUT_DIR_NAME: &str = "out";
const STATE_FILE_NAME: &str = "state.json";
const BUILD_SCRIPT_DIR_NAME: &str = "build-script";

static RHAI_ENGINE: RhaiBuildScriptEngine = RhaiBuildScriptEngine;
static ENGINES: [&dyn BuildScriptEngine; 1] = [&RHAI_ENGINE];

#[derive(Debug, Clone)]
pub(crate) struct BuildScriptResult {
    pub(crate) output: BuildScriptOutput,
    pub(crate) fingerprint: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct BuildScriptState {
    version: u32,
    script_hash: String,
    context_key: String,
    input_hashes: Vec<(PathBuf, String)>,
    output: BuildScriptOutput,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run_build_script(
    project: &Project,
    features: &[String],
    release: bool,
    offline: bool,
    ui: Ui,
) -> Result<Option<BuildScriptResult>> {
    let Some(script_path) = project.manifest.build_script_path(&project.root) else {
        return Ok(None);
    };
    if !script_path.is_file() {
        bail!(
            "configured build script `{}` does not exist",
            script_path.display()
        );
    }
    let engine = engine_for(&script_path).ok_or_else(|| {
        let available = ENGINES
            .iter()
            .map(|candidate| {
                format!(
                    "{} ({})",
                    candidate.language(),
                    candidate
                        .extensions()
                        .iter()
                        .map(|extension| format!(".{extension}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::anyhow!(
            "unsupported build script `{}`: no engine handles its file extension (available engines: {available})",
            script_path.display()
        )
    })?;

    let script_bytes = std::fs::read(&script_path)
        .with_context(|| format!("failed to read build script `{}`", script_path.display()))?;
    let script_hash = hash_bytes(&script_bytes);
    let profile = if release { "release" } else { "debug" };
    let context_key = context_key(
        engine.language(),
        &script_path,
        &project.manifest.package.name,
        &project.manifest.package.version,
        profile,
        features,
    );
    let work_dir = project.work_dir(release);
    let state_dir = work_dir.join(BUILD_SCRIPT_DIR_NAME);
    let out_dir = state_dir.join(OUT_DIR_NAME);
    let state_path = state_dir.join(STATE_FILE_NAME);

    if let Some(result) = load_cached(&state_path, &script_hash, &context_key)? {
        ui.verbose(&format!(
            "Using cached build script output for `{}`",
            script_path.display()
        ));
        return Ok(Some(result));
    }

    if state_path.exists() {
        std::fs::remove_file(&state_path).with_context(|| {
            format!(
                "failed to remove stale build script state `{}`",
                state_path.display()
            )
        })?;
    }
    if out_dir.exists() {
        std::fs::remove_dir_all(&out_dir).with_context(|| {
            format!(
                "failed to clean build script output directory `{}`",
                out_dir.display()
            )
        })?;
    }
    std::fs::create_dir_all(&out_dir).with_context(|| {
        format!(
            "failed to create build script output directory `{}`",
            out_dir.display()
        )
    })?;
    let cache_dir = sprocket_home().join("build-cache");
    std::fs::create_dir_all(&cache_dir).with_context(|| {
        format!(
            "failed to create build script cache directory `{}`",
            cache_dir.display()
        )
    })?;

    ui.status(
        "Running",
        &format!("build script `{}`", script_path.display()),
    );
    let request = BuildScriptRequest {
        script_path: &script_path,
        project_root: &project.root,
        out_dir: &out_dir,
        cache_dir: &cache_dir,
        package_name: &project.manifest.package.name,
        package_version: &project.manifest.package.version,
        profile,
        features,
        offline,
        ui,
    };
    let output = engine
        .run(&request)
        .with_context(|| format!("build script `{}` failed", script_path.display()))?;
    let output = normalize_output(&project.root, output)?;

    let mut input_hashes = Vec::with_capacity(output.rerun_if_changed.len());
    for path in &output.rerun_if_changed {
        input_hashes.push((path.clone(), hash_input_path(path)?));
    }

    let state = BuildScriptState {
        version: STATE_VERSION,
        script_hash,
        context_key,
        input_hashes,
        output,
    };
    let serialized =
        serde_json::to_string_pretty(&state).context("failed to serialize build script state")?;
    std::fs::create_dir_all(&state_dir).with_context(|| {
        format!(
            "failed to create build script state directory `{}`",
            state_dir.display()
        )
    })?;
    std::fs::write(&state_path, &serialized).with_context(|| {
        format!(
            "failed to write build script state `{}`",
            state_path.display()
        )
    })?;
    let fingerprint = hash_bytes(serialized.as_bytes());
    Ok(Some(BuildScriptResult {
        output: state.output,
        fingerprint,
    }))
}

fn engine_for(script_path: &Path) -> Option<&'static dyn BuildScriptEngine> {
    let extension = script_path.extension()?.to_str()?;
    ENGINES.iter().copied().find(|engine| {
        engine
            .extensions()
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(extension))
    })
}

fn load_cached(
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

fn normalize_output(root: &Path, mut output: BuildScriptOutput) -> Result<BuildScriptOutput> {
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

fn context_key(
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

fn hash_input_path(path: &Path) -> Result<String> {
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

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
