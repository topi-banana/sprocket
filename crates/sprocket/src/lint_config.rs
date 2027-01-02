use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use sprocket_linter::{LintLevel, LinterConfig, Nullability, NullabilityRule};

use crate::workspace::Workspace;

/// Load linter settings from `Sprocket.toml` `[lints]` tables.
///
/// Rule levels and rule-specific options both live in the manifest. Workspace
/// defaults come from `[workspace.lints]` and member values override them.
pub(crate) fn load(
    manifest_path: Option<&Path>,
    target_dir: Option<&Path>,
) -> Result<LinterConfig> {
    let mut config = LinterConfig::default();
    let cwd = std::env::current_dir().context("failed to determine current directory")?;
    let workspace = Workspace::discover(manifest_path, target_dir).ok();
    let base_dir = discover_base_dir(manifest_path, workspace.as_ref(), &cwd);

    for manifest in discover_manifests(manifest_path, workspace.as_ref(), &base_dir) {
        let table = read_toml_table(&manifest)?;
        apply_manifest_lints(&table, &mut config).with_context(|| {
            format!("failed to parse lint settings in `{}`", manifest.display())
        })?;
    }

    Ok(config)
}

fn discover_base_dir(
    manifest_path: Option<&Path>,
    workspace: Option<&Workspace>,
    cwd: &Path,
) -> PathBuf {
    if let Some(workspace) = workspace {
        if let Some(index) = workspace.current_member
            && let Some(member) = workspace.members.get(index)
        {
            return member.root.clone();
        }
        return workspace.root.clone();
    }
    if let Some(path) = manifest_path {
        if path.is_dir() {
            return path.to_path_buf();
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            return parent.to_path_buf();
        }
    }
    cwd.to_path_buf()
}

fn discover_manifests(
    manifest_path: Option<&Path>,
    workspace: Option<&Workspace>,
    base_dir: &Path,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(workspace) = workspace {
        push_unique(&mut paths, workspace.manifest_path.clone());
        if let Some(index) = workspace.current_member
            && let Some(member) = workspace.members.get(index)
        {
            push_unique(&mut paths, member.manifest_path.clone());
        }
    } else if let Some(path) = manifest_path {
        let resolved = if path.is_dir() {
            path.join("Sprocket.toml")
        } else {
            path.to_path_buf()
        };
        if resolved.is_file() {
            paths.push(resolved);
        }
    }
    if paths.is_empty()
        && let Some(found) = find_upward_file(base_dir, "Sprocket.toml")
    {
        paths.push(found);
    }
    paths
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.contains(&path) {
        paths.push(path);
    }
}

fn find_upward_file(start: &Path, name: &str) -> Option<PathBuf> {
    let mut current = Some(start);
    while let Some(directory) = current {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        current = directory.parent();
    }
    None
}

fn read_toml_table(path: &Path) -> Result<toml::Table> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read `{}`", path.display()))?;
    let value: toml::Value =
        toml::from_str(&text).with_context(|| format!("failed to parse `{}`", path.display()))?;
    match value {
        toml::Value::Table(table) => Ok(table),
        _ => bail!("`{}` must contain a TOML table", path.display()),
    }
}

fn parse_nullability_rule(value: &toml::Value) -> Result<NullabilityRule> {
    match value {
        toml::Value::String(text) => match normalize(text).as_str() {
            "enforce" => Ok(NullabilityRule::Enforce),
            "nullable" => Ok(NullabilityRule::Default(Nullability::Nullable)),
            "nonnull" => Ok(NullabilityRule::Default(Nullability::NonNull)),
            _ => bail!(
                "invalid nullability rule `{text}`: expected `enforce` or a default of `nullable`/`non-null`"
            ),
        },
        toml::Value::Table(table) => {
            if let Some(rule) = table.get("rule") {
                return parse_nullability_rule(rule);
            }
            if let Some(default) = table.get("default").or_else(|| table.get("fallback")) {
                return Ok(NullabilityRule::Default(parse_nullability(default)?));
            }
            if table.get("enforce").and_then(toml::Value::as_bool) == Some(true) {
                return Ok(NullabilityRule::Enforce);
            }
            bail!(
                "invalid `nullability` table: use `rule = \"enforce\"` or `default = \"nullable\"|\"non-null\"`"
            )
        }
        _ => bail!("invalid `nullability` value: expected a string or table"),
    }
}

fn parse_nullability(value: &toml::Value) -> Result<Nullability> {
    let Some(text) = value.as_str() else {
        bail!("nullability default must be a string");
    };
    match normalize(text).as_str() {
        "nullable" | "null" => Ok(Nullability::Nullable),
        "nonnull" | "notnull" => Ok(Nullability::NonNull),
        _ => bail!("invalid nullability `{text}`: expected `nullable` or `non-null`"),
    }
}

fn apply_manifest_lints(table: &toml::Table, config: &mut LinterConfig) -> Result<()> {
    if let Some(workspace) = table.get("workspace").and_then(toml::Value::as_table)
        && let Some(lints) = workspace.get("lints")
    {
        apply_lints_value(lints, config)?;
    }
    if let Some(lints) = table.get("lints") {
        apply_lints_value(lints, config)?;
    }
    Ok(())
}

fn apply_lints_value(value: &toml::Value, config: &mut LinterConfig) -> Result<()> {
    let Some(table) = value.as_table() else {
        return Ok(());
    };
    for tool in ["lint", "sprocket", "sprocket-linter", "sprocket_linter"] {
        if let Some(sub) = table.get(tool).and_then(toml::Value::as_table) {
            apply_rule_entries(sub, config)?;
        }
    }
    for (key, value) in table {
        if matches!(
            key.as_str(),
            "workspace" | "lint" | "sprocket" | "sprocket-linter" | "sprocket_linter"
        ) {
            continue;
        }
        apply_rule_entry(key, value, config)?;
    }
    Ok(())
}

fn apply_rule_entries(table: &toml::Table, config: &mut LinterConfig) -> Result<()> {
    for (key, value) in table {
        if key == "workspace" {
            continue;
        }
        apply_rule_entry(key, value, config)?;
    }
    Ok(())
}

fn apply_rule_entry(key: &str, value: &toml::Value, config: &mut LinterConfig) -> Result<()> {
    let normalized = normalize(key);
    if matches!(normalized.as_str(), "nullability" | "nullabilityrule") {
        if let Some(text) = value.as_str() {
            match normalize(text).as_str() {
                "enforce" | "nullable" | "nonnull" => {
                    config.nullability = parse_nullability_rule(value)?;
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    let level = parse_lint_level_value(value)?;
    match normalized.as_str() {
        "nullability" | "nullabilityrule" => {
            if let Some(level) = level {
                config.nullability_level = level;
            }
            if is_nullability_options_table(value) {
                config.nullability = parse_nullability_rule(value)?;
            }
        }
        "unusedvariable" | "unusedvariables" => {
            if let Some(level) = level {
                config.unused_variables = level_enabled(level);
            }
        }
        "emptyblock" => {
            if let Some(level) = level {
                config.empty_block = level_enabled(level);
            }
        }
        "naming" => {
            if let Some(level) = level {
                config.naming = level_enabled(level);
            }
        }
        "type" | "typeerror" | "typeerrors" => {
            if let Some(level) = level {
                config.type_errors = level_enabled(level);
            }
        }
        _ => {}
    }
    Ok(())
}

fn is_nullability_options_table(value: &toml::Value) -> bool {
    let toml::Value::Table(table) = value else {
        return false;
    };
    table.contains_key("rule")
        || table.contains_key("default")
        || table.contains_key("fallback")
        || table.contains_key("enforce")
}

const fn level_enabled(level: LintLevel) -> bool {
    !matches!(level, LintLevel::Allow)
}

fn parse_lint_level_value(value: &toml::Value) -> Result<Option<LintLevel>> {
    match value {
        toml::Value::String(text) => Ok(Some(parse_lint_level(text)?)),
        toml::Value::Boolean(enabled) => Ok(Some(if *enabled {
            LintLevel::Warn
        } else {
            LintLevel::Allow
        })),
        toml::Value::Table(table) => match table.get("level") {
            Some(toml::Value::String(text)) => Ok(Some(parse_lint_level(text)?)),
            Some(_) => bail!("lint `level` must be a string"),
            None => Ok(None),
        },
        _ => Ok(None),
    }
}

fn parse_lint_level(text: &str) -> Result<LintLevel> {
    match normalize(text).as_str() {
        "allow" | "off" | "disabled" => Ok(LintLevel::Allow),
        "warn" | "warning" => Ok(LintLevel::Warn),
        "deny" | "error" => Ok(LintLevel::Deny),
        _ => bail!("invalid lint level `{text}`: expected `allow`, `warn`, or `deny`"),
    }
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}
