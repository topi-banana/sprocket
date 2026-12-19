use std::path::Path;

use anyhow::{Context as _, Result};
use walkdir::WalkDir;

use crate::ui::Ui;
use crate::workspace::Workspace;

use super::Context;

pub(super) fn run(context: Context<'_>) -> Result<()> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    clean_target(&workspace.target_dir, context.ui)
}

fn clean_target(target_dir: &Path, ui: Ui) -> Result<()> {
    if !target_dir.exists() {
        return Ok(());
    }
    let mut files = 0_u64;
    let mut bytes = 0_u64;
    for entry in WalkDir::new(target_dir).follow_links(false) {
        let entry = entry.with_context(|| format!("failed to walk `{}`", target_dir.display()))?;
        if entry.file_type().is_file() {
            files += 1;
            bytes += entry.metadata().map_or(0, |metadata| metadata.len());
        }
    }
    std::fs::remove_dir_all(target_dir)
        .with_context(|| format!("failed to remove `{}`", target_dir.display()))?;
    ui.status(
        "Removed",
        &format!("{files} files, {} total", format_bytes(bytes)),
    );
    Ok(())
}

#[allow(clippy::cast_precision_loss)]
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes}B")
    } else {
        format!("{value:.1}{}", UNITS[unit])
    }
}
