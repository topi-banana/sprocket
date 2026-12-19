use std::path::Path;

use anyhow::{Context as _, Result, anyhow};

use crate::manifest::WorkspaceSection;
use crate::ui::Ui;
use crate::workspace::matches_member_pattern;

pub(super) fn register_in_workspace(directory: &Path, ui: Ui) -> Result<bool> {
    let canonical_dir = directory
        .canonicalize()
        .with_context(|| format!("failed to resolve `{}`", directory.display()))?;
    let Some(parent) = canonical_dir.parent() else {
        return Ok(false);
    };
    let mut current = parent;
    loop {
        let manifest = current.join("Sprocket.toml");
        if manifest.is_file() {
            let text = std::fs::read_to_string(&manifest)
                .with_context(|| format!("failed to read `{}`", manifest.display()))?;
            let value: toml::Value = toml::from_str(&text)
                .with_context(|| format!("failed to parse `{}`", manifest.display()))?;
            let Some(workspace_value) = value.get("workspace") else {
                return Ok(false);
            };
            let section: WorkspaceSection =
                workspace_value.clone().try_into().with_context(|| {
                    format!("failed to parse [workspace] in `{}`", manifest.display())
                })?;
            let relative = canonical_dir
                .strip_prefix(current)
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if relative.is_empty() || relative == "." {
                return Ok(false);
            }
            if section
                .exclude
                .iter()
                .any(|pattern| matches_member_pattern(pattern, &relative))
            {
                return Ok(true);
            }
            if section
                .members
                .iter()
                .any(|pattern| matches_member_pattern(pattern, &relative))
            {
                return Ok(true);
            }
            let mut document: toml_edit::DocumentMut = text
                .parse()
                .with_context(|| format!("failed to parse `{}`", manifest.display()))?;
            let root = document.as_table_mut();
            let workspace_table = root
                .get_mut("workspace")
                .and_then(toml_edit::Item::as_table_mut)
                .ok_or_else(|| {
                    anyhow!("`[workspace]` in `{}` is not a table", manifest.display())
                })?;
            if !workspace_table.contains_key("members") {
                workspace_table.insert(
                    "members",
                    toml_edit::Item::Value(toml_edit::Value::Array(toml_edit::Array::new())),
                );
            }
            let members = workspace_table
                .get_mut("members")
                .and_then(toml_edit::Item::as_array_mut)
                .ok_or_else(|| {
                    anyhow!(
                        "`workspace.members` in `{}` is not an array",
                        manifest.display()
                    )
                })?;
            members.push(relative.as_str());
            std::fs::write(&manifest, document.to_string())
                .with_context(|| format!("failed to write `{}`", manifest.display()))?;
            ui.verbose(&format!(
                "Added `{relative}` to workspace members in `{}`",
                manifest.display()
            ));
            return Ok(true);
        }
        match current.parent() {
            Some(parent) => current = parent,
            None => return Ok(false),
        }
    }
}
