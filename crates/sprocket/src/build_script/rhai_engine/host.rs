use std::fs;

use rhai::serde::to_dynamic;
use rhai::{Dynamic, Engine};

use crate::build_script::engine::BuildScriptRequest;

use super::{RhaiResult, resolve_path, runtime_error};

#[allow(clippy::too_many_lines)]
pub(super) fn register_host_functions(engine: &mut Engine, request: &BuildScriptRequest<'_>) {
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

    super::archive::register_unzip(engine, &root);
    super::download::register_download(engine, request, &root);
}
