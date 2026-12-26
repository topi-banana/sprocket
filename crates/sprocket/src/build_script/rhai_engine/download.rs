use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use rhai::Engine;

use crate::build_script::engine::BuildScriptRequest;

use super::{RhaiResult, resolve_path, runtime_error};

pub(super) fn register_download(
    engine: &mut Engine,
    request: &BuildScriptRequest<'_>,
    root: &Path,
) {
    let root_download = root.to_path_buf();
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
