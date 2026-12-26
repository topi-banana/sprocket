use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::build::Project;
use crate::paths::sprocket_home;
use crate::ui::Ui;

use super::cache::{context_key, hash_bytes, hash_input_path, load_cached};
use super::engine::{BuildScriptEngine, BuildScriptRequest};
use super::normalize::normalize_output;
use super::{
    BUILD_SCRIPT_DIR_NAME, BuildScriptResult, BuildScriptState, ENGINES, OUT_DIR_NAME,
    STATE_FILE_NAME, STATE_VERSION,
};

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
