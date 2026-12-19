use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct WorkspaceSection {
    #[serde(default)]
    pub(crate) members: Vec<String>,
    #[serde(default)]
    pub(crate) exclude: Vec<String>,
    #[serde(default, rename = "default-members", alias = "default_members")]
    pub(crate) default_members: Vec<String>,
    #[serde(default)]
    pub(crate) dependencies: BTreeMap<String, toml::Value>,
    #[serde(default)]
    pub(crate) package: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct WorkspaceDefaults {
    pub(crate) package: BTreeMap<String, toml::Value>,
    pub(crate) dependencies: BTreeMap<String, toml::Value>,
    pub(crate) repositories: Option<toml::Value>,
    pub(crate) root: PathBuf,
}

pub(super) fn apply_workspace_defaults(
    root: &mut toml::Table,
    defaults: &WorkspaceDefaults,
) -> Result<()> {
    if !root.contains_key("repositories")
        && let Some(repositories) = &defaults.repositories
    {
        root.insert("repositories".to_owned(), repositories.clone());
    }
    if let Some(package) = root.get_mut("package").and_then(toml::Value::as_table_mut) {
        for (key, value) in package.iter_mut() {
            if is_workspace_inherit(value) {
                let inherited = defaults.package.get(key).cloned().ok_or_else(|| {
                    anyhow::anyhow!(
                        "field `package.{key}` inherits from workspace.package, but `{key}` is not defined there"
                    )
                })?;
                *value = inherited;
            }
        }
    }
    for section in [
        "dependencies",
        "dev-dependencies",
        "dev_dependencies",
        "test-dependencies",
        "test_dependencies",
        "build-dependencies",
        "build_dependencies",
        "annotation-processors",
        "annotation_processors",
    ] {
        if let Some(dependencies) = root.get_mut(section).and_then(toml::Value::as_table_mut) {
            for (key, value) in dependencies.iter_mut() {
                let Some(table) = value.as_table() else {
                    continue;
                };
                if table
                    .get("workspace")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false)
                {
                    let base = defaults.dependencies.get(key).cloned().ok_or_else(|| {
                        anyhow::anyhow!(
                            "dependency `{key}` in [{section}] inherits from workspace.dependencies, but `{key}` is not defined there"
                        )
                    })?;
                    *value = merge_workspace_dependency(base, table, &defaults.root)?;
                }
            }
        }
    }
    Ok(())
}

fn is_workspace_inherit(value: &toml::Value) -> bool {
    value
        .as_table()
        .and_then(|table| table.get("workspace"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false)
}

fn merge_workspace_dependency(
    base: toml::Value,
    member_overrides: &toml::Table,
    workspace_root: &Path,
) -> Result<toml::Value> {
    let mut merged = match base {
        toml::Value::String(version) => {
            let mut table = toml::Table::new();
            table.insert("version".to_owned(), toml::Value::String(version));
            table
        }
        toml::Value::Table(table) => table,
        _ => anyhow::bail!("workspace dependency must be a version string or table"),
    };
    for (key, value) in member_overrides {
        if key == "workspace" {
            continue;
        }
        merged.insert(key.clone(), value.clone());
    }
    if let Some(toml::Value::String(path)) = merged.get("path") {
        let path = Path::new(path);
        if !path.is_absolute() {
            let absolute = workspace_root.join(path);
            merged.insert(
                "path".to_owned(),
                toml::Value::String(absolute.to_string_lossy().into_owned()),
            );
        }
    }
    Ok(toml::Value::Table(merged))
}
