use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Result, anyhow};
use rhai::serde::to_dynamic;
use rhai::{Dynamic, Engine, EvalAltResult, Position};

use super::engine::{BuildScriptEngine, BuildScriptRequest};
use super::output::BuildScriptOutput;

type RhaiResult<T> = std::result::Result<T, Box<EvalAltResult>>;

pub(crate) struct RhaiBuildScriptEngine;

impl BuildScriptEngine for RhaiBuildScriptEngine {
    fn language(&self) -> &'static str {
        "rhai"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["rhai"]
    }

    fn run(&self, request: &BuildScriptRequest<'_>) -> Result<BuildScriptOutput> {
        let output = Arc::new(Mutex::new(BuildScriptOutput::default()));
        let mut engine = Engine::new();
        let ui = request.ui;
        engine.on_print(move |message| ui.verbose(message));

        register_context(&mut engine, request);
        register_output_functions(&mut engine, Arc::clone(&output));
        register_host_functions(&mut engine, request);

        engine
            .run_file(request.script_path.into())
            .map_err(|error| anyhow!("{error}"))?;

        let output = output
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(output)
    }
}

#[allow(clippy::unnecessary_box_returns)]
fn runtime_error(message: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(message.into()),
        Position::NONE,
    ))
}

fn register_context(engine: &mut Engine, request: &BuildScriptRequest<'_>) {
    let project_dir = request.project_root.to_string_lossy().into_owned();
    engine.register_fn("project_dir", move || project_dir.clone());

    let out_dir = request.out_dir.to_string_lossy().into_owned();
    engine.register_fn("out_dir", move || out_dir.clone());

    let cache_dir = request.cache_dir.to_string_lossy().into_owned();
    engine.register_fn("cache_dir", move || cache_dir.clone());

    let package_name = request.package_name.to_owned();
    engine.register_fn("package_name", move || package_name.clone());

    let package_version = request.package_version.to_owned();
    engine.register_fn("package_version", move || package_version.clone());

    let profile = request.profile.to_owned();
    engine.register_fn("profile", move || profile.clone());

    let features = request.features.to_vec();
    let features_list = features.clone();
    engine.register_fn("features", move || -> rhai::Array {
        features_list
            .iter()
            .map(|feature| Dynamic::from(feature.clone()))
            .collect()
    });

    let features_alias = features.clone();
    engine.register_fn("enabled_features", move || -> rhai::Array {
        features_alias
            .iter()
            .map(|feature| Dynamic::from(feature.clone()))
            .collect()
    });

    let features_contains = features.clone();
    engine.register_fn("has_feature", move |name: &str| {
        features_contains.iter().any(|feature| feature == name)
    });

    let features_enabled = features.clone();
    engine.register_fn("feature_enabled", move |name: &str| {
        features_enabled.iter().any(|feature| feature == name)
    });

    let features_enabled_alias = features;
    engine.register_fn("is_feature_enabled", move |name: &str| {
        features_enabled_alias.iter().any(|feature| feature == name)
    });

    let offline = request.offline;
    engine.register_fn("offline", move || offline);
}

fn register_output_functions(engine: &mut Engine, output: Arc<Mutex<BuildScriptOutput>>) {
    let state = Arc::clone(&output);
    engine.register_fn("add_source_dir", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.source_dirs.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("add_resource_dir", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.resource_dirs.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("add_classpath", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.classpath.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("embed_jar", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.embed_jars.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("set_manifest_attribute", move |key: &str, value: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.manifest.insert(key.to_owned(), value.to_owned());
    });

    let state = output;
    engine.register_fn("rerun_if_changed", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.rerun_if_changed.push(PathBuf::from(path));
    });
}

fn resolve_path(root: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

#[allow(clippy::too_many_lines)]
fn register_host_functions(engine: &mut Engine, request: &BuildScriptRequest<'_>) {
    let root = request.project_root.to_path_buf();
    let root_read = root.clone();
    engine.register_fn("read_file", move |path: &str| -> RhaiResult<String> {
        let full = resolve_path(&root_read, path);
        fs::read_to_string(&full)
            .map_err(|error| runtime_error(format!("failed to read `{}`: {error}", full.display())))
    });

    let root_write = root.clone();
    engine.register_fn(
        "write_file",
        move |path: &str, contents: &str| -> RhaiResult<()> {
            let full = resolve_path(&root_write, path);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    runtime_error(format!(
                        "failed to create directory `{}`: {error}",
                        parent.display()
                    ))
                })?;
            }
            fs::write(&full, contents).map_err(|error| {
                runtime_error(format!("failed to write `{}`: {error}", full.display()))
            })
        },
    );

    let root_copy = root.clone();
    engine.register_fn("copy_file", move |from: &str, to: &str| -> RhaiResult<()> {
        let from_full = resolve_path(&root_copy, from);
        let to_full = resolve_path(&root_copy, to);
        if let Some(parent) = to_full.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                runtime_error(format!(
                    "failed to create directory `{}`: {error}",
                    parent.display()
                ))
            })?;
        }
        fs::copy(&from_full, &to_full).map_err(|error| {
            runtime_error(format!(
                "failed to copy `{}` to `{}`: {error}",
                from_full.display(),
                to_full.display()
            ))
        })?;
        Ok(())
    });

    let root_mkdir = root.clone();
    engine.register_fn("create_dir", move |path: &str| -> RhaiResult<()> {
        let full = resolve_path(&root_mkdir, path);
        fs::create_dir_all(&full).map_err(|error| {
            runtime_error(format!(
                "failed to create directory `{}`: {error}",
                full.display()
            ))
        })
    });

    let root_exists = root.clone();
    engine.register_fn("exists", move |path: &str| -> bool {
        resolve_path(&root_exists, path).exists()
    });

    engine.register_fn("replace_all", |text: &str, from: &str, to: &str| {
        text.replace(from, to)
    });

    engine.register_fn("parse_json", |text: &str| -> RhaiResult<Dynamic> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|error| runtime_error(format!("failed to parse JSON: {error}")))?;
        to_dynamic(value)
            .map_err(|error| runtime_error(format!("failed to convert JSON value: {error}")))
    });

    let root_unzip = root.clone();
    engine.register_fn(
        "unzip",
        move |archive: &str, dest: &str| -> RhaiResult<()> {
            let archive_path = resolve_path(&root_unzip, archive);
            let dest_path = resolve_path(&root_unzip, dest);
            fs::create_dir_all(&dest_path).map_err(|error| {
                runtime_error(format!(
                    "failed to create directory `{}`: {error}",
                    dest_path.display()
                ))
            })?;
            let file = File::open(&archive_path).map_err(|error| {
                runtime_error(format!(
                    "failed to open zip archive `{}`: {error}",
                    archive_path.display()
                ))
            })?;
            let mut zip = zip::ZipArchive::new(file).map_err(|error| {
                runtime_error(format!(
                    "failed to read zip archive `{}`: {error}",
                    archive_path.display()
                ))
            })?;
            for index in 0..zip.len() {
                let mut entry = zip
                    .by_index(index)
                    .map_err(|error| runtime_error(format!("failed to read zip entry: {error}")))?;
                let Some(relative) = entry.enclosed_name() else {
                    continue;
                };
                let target = dest_path.join(relative);
                if entry.is_dir() {
                    fs::create_dir_all(&target).map_err(|error| {
                        runtime_error(format!(
                            "failed to create directory `{}`: {error}",
                            target.display()
                        ))
                    })?;
                    continue;
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|error| {
                        runtime_error(format!(
                            "failed to create directory `{}`: {error}",
                            parent.display()
                        ))
                    })?;
                }
                let mut out = File::create(&target).map_err(|error| {
                    runtime_error(format!("failed to create `{}`: {error}", target.display()))
                })?;
                io::copy(&mut entry, &mut out).map_err(|error| {
                    runtime_error(format!("failed to extract `{}`: {error}", target.display()))
                })?;
            }
            Ok(())
        },
    );

    let root_download = root;
    let ui = request.ui;
    let offline = request.offline;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(300))
        .timeout_write(Duration::from_secs(30))
        .build();
    engine.register_fn(
        "download",
        move |url: &str, dest: &str| -> RhaiResult<String> {
            let dest_path = resolve_path(&root_download, dest);
            if dest_path.is_file() {
                return Ok(dest_path.to_string_lossy().into_owned());
            }
            if offline {
                return Err(runtime_error(format!(
                    "offline mode: `{}` is not cached (required to download {url})",
                    dest_path.display()
                )));
            }
            let Some(file_name) = dest_path.file_name() else {
                return Err(runtime_error(format!(
                    "download destination `{}` has no file name",
                    dest_path.display()
                )));
            };
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    runtime_error(format!(
                        "failed to create download directory `{}`: {error}",
                        parent.display()
                    ))
                })?;
            }
            ui.status("Downloading", url);
            let response = agent
                .get(url)
                .call()
                .map_err(|error| runtime_error(format!("failed to download `{url}`: {error}")))?;
            let part_name = format!("{}.part", file_name.to_string_lossy());
            let part_path = dest_path.with_file_name(part_name);
            let mut file = File::create(&part_path).map_err(|error| {
                runtime_error(format!(
                    "failed to create `{}`: {error}",
                    part_path.display()
                ))
            })?;
            let mut reader = response.into_reader();
            io::copy(&mut reader, &mut file).map_err(|error| {
                runtime_error(format!(
                    "failed to write `{}`: {error}",
                    part_path.display()
                ))
            })?;
            file.flush().map_err(|error| {
                runtime_error(format!(
                    "failed to flush `{}`: {error}",
                    part_path.display()
                ))
            })?;
            drop(file);
            fs::rename(&part_path, &dest_path).map_err(|error| {
                runtime_error(format!(
                    "failed to move download `{}` to `{}`: {error}",
                    part_path.display(),
                    dest_path.display()
                ))
            })?;
            Ok(dest_path.to_string_lossy().into_owned())
        },
    );
}
