use std::fs::{self, File};
use std::io;
use std::path::Path;

use rhai::Engine;

use super::{RhaiResult, resolve_path, runtime_error};

pub(super) fn register_unzip(engine: &mut Engine, root: &Path) {
    let root = root.to_path_buf();
    engine.register_fn(
        "unzip",
        move |archive: &str, dest: &str| -> RhaiResult<()> {
            let archive_path = resolve_path(&root, archive);
            let dest_path = resolve_path(&root, dest);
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
}
