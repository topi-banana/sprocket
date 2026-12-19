use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub(crate) const CENTRAL_REPOSITORY: &str = "https://repo1.maven.org/maven2";

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) package: Package,
    #[serde(default)]
    pub(crate) dependencies: BTreeMap<String, DependencySpec>,
    #[serde(
        default,
        rename = "dev-dependencies",
        alias = "dev_dependencies",
        alias = "test-dependencies",
        alias = "test_dependencies"
    )]
    pub(crate) dev_dependencies: BTreeMap<String, DependencySpec>,
    #[serde(default, rename = "build-dependencies", alias = "build_dependencies")]
    pub(crate) build_dependencies: BTreeMap<String, DependencySpec>,
    #[serde(
        default,
        rename = "annotation-processors",
        alias = "annotation_processors"
    )]
    annotation_processors: BTreeMap<String, DependencySpec>,
    #[serde(default)]
    repositories: Option<RepositoriesSpec>,
    #[serde(default)]
    lib: Option<LibConfig>,
    #[serde(default)]
    pub(crate) bin: Vec<BinConfig>,
    #[serde(default)]
    pub(crate) build: BuildConfig,
    #[serde(default)]
    test: TestConfig,
}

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

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) edition: Option<String>,
    #[serde(
        default,
        alias = "java-version",
        alias = "java",
        alias = "java_version"
    )]
    java_version: Option<String>,
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) license: Option<String>,
    #[serde(default)]
    pub(crate) authors: Vec<String>,
    #[serde(default)]
    pub(crate) repository: Option<String>,
    #[serde(default)]
    pub(crate) homepage: Option<String>,
    #[serde(default)]
    pub(crate) documentation: Option<String>,
    #[serde(default)]
    pub(crate) readme: Option<String>,
    #[serde(default)]
    pub(crate) keywords: Vec<String>,
    #[serde(default)]
    pub(crate) categories: Vec<String>,
    #[serde(default)]
    pub(crate) publish: Option<bool>,
    #[serde(
        default,
        alias = "main-class",
        alias = "main_class",
        alias = "mainClass",
        alias = "main"
    )]
    pub(crate) main_class: Option<String>,
}

impl Package {
    pub(crate) fn java_release(&self, build: &BuildConfig) -> Result<Option<String>> {
        let raw = build
            .release
            .as_deref()
            .or(self.java_version.as_deref())
            .or(self.edition.as_deref());
        raw.map(parse_java_release).transpose()
    }
}

fn parse_java_release(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let mapped = match trimmed {
        "2015" | "1.8" | "8" => "8",
        "2018" => "11",
        "2021" => "17",
        "2024" => "21",
        other => other,
    };
    if mapped.is_empty() || !mapped.chars().all(|c| c.is_ascii_digit()) {
        bail!(
            "invalid Java edition `{raw}`: expected a Java release such as \"8\", \"11\", \"17\", or \"21\""
        );
    }
    Ok(mapped.to_owned())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum DependencySpec {
    Version(String),
    Table(DependencyTable),
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct DependencyTable {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default, alias = "name")]
    artifact: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    classifier: Option<String>,
    #[serde(default, rename = "type", alias = "packaging")]
    kind: Option<String>,
    #[serde(default, alias = "exclusions", alias = "exclude")]
    excludes: Vec<ExclusionSpec>,
    #[serde(default)]
    transitive: Option<bool>,
    #[serde(default)]
    force: bool,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    workspace: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum ExclusionSpec {
    Text(String),
    Table {
        #[serde(default)]
        group: Option<String>,
        #[serde(default, alias = "module", alias = "name")]
        artifact: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedDependency {
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: Option<String>,
    pub(crate) scope: Option<String>,
    pub(crate) classifier: Option<String>,
    pub(crate) kind: Option<String>,
    pub(crate) exclusions: Vec<Exclusion>,
    pub(crate) transitive: bool,
    pub(crate) force: bool,
    pub(crate) path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Exclusion {
    pub(crate) group: String,
    pub(crate) artifact: String,
}

impl Exclusion {
    pub(crate) fn matches(&self, group: &str, artifact: &str) -> bool {
        let group_matches = self.group == "*" || self.group == group;
        let artifact_matches = self.artifact == "*" || self.artifact == artifact;
        group_matches && artifact_matches
    }
}

impl Manifest {
    pub(crate) fn load_with_workspace(
        path: &Path,
        defaults: Option<&WorkspaceDefaults>,
    ) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read manifest at `{}`", path.display()))?;
        let mut value: toml::Value = toml::from_str(&text)
            .with_context(|| format!("failed to parse manifest at `{}`", path.display()))?;
        if let Some(defaults) = defaults {
            let root = value.as_table_mut().ok_or_else(|| {
                anyhow::anyhow!("manifest at `{}` must be a TOML table", path.display())
            })?;
            apply_workspace_defaults(root, defaults)
                .with_context(|| format!("failed to parse manifest at `{}`", path.display()))?;
        }
        let manifest: Self = value
            .try_into()
            .with_context(|| format!("failed to parse manifest at `{}`", path.display()))?;
        manifest
            .validate()
            .with_context(|| format!("failed to parse manifest at `{}`", path.display()))?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        let name = &self.package.name;
        if name.trim().is_empty()
            || name.contains(['/', '\\', ':', '\0'])
            || name == "."
            || name == ".."
        {
            bail!("package name `{name}` is not valid");
        }
        if self.package.version.trim().is_empty() {
            bail!("package version must not be empty");
        }
        Ok(())
    }

    pub(crate) fn repository_urls(&self) -> Result<Vec<String>> {
        Self::repository_urls_from_spec(self.repositories.as_ref())
    }

    fn repository_urls_from_spec(spec: Option<&RepositoriesSpec>) -> Result<Vec<String>> {
        let mut urls: Vec<String> = Vec::new();
        let mut include_central = true;
        let mut central_first = false;

        if let Some(spec) = spec {
            match spec {
                RepositoriesSpec::Url(url) => push_repo_url(&mut urls, url)?,
                RepositoriesSpec::List(items) => {
                    for item in items {
                        match item {
                            toml::Value::String(url) => push_repo_url(&mut urls, url)?,
                            toml::Value::Table(table) => {
                                if let Some(url) = table_url(table) {
                                    push_repo_url(&mut urls, &url)?;
                                } else if let Some(name) =
                                    table.get("name").and_then(toml::Value::as_str)
                                {
                                    bail!("repository `{name}` is missing a `url`");
                                } else {
                                    bail!("repository entry is missing a `url`");
                                }
                            }
                            _ => bail!("repository entries must be URLs or tables with a `url`"),
                        }
                    }
                }
                RepositoriesSpec::Map(map) => {
                    for (name, value) in map {
                        match value {
                            toml::Value::Boolean(enabled) => {
                                if name == "central" {
                                    include_central = *enabled;
                                    if *enabled {
                                        central_first = true;
                                    }
                                } else if *enabled {
                                    bail!(
                                        "repository `{name}` must be a URL string or table with `url`"
                                    );
                                }
                            }
                            toml::Value::String(url) => push_repo_url(&mut urls, url)?,
                            toml::Value::Table(table) => {
                                if name == "central" {
                                    if let Some(enabled) =
                                        table.get("enabled").and_then(toml::Value::as_bool)
                                    {
                                        include_central = enabled;
                                        if enabled {
                                            central_first = true;
                                        }
                                    }
                                    if let Some(url) = table_url(table) {
                                        push_repo_url(&mut urls, &url)?;
                                    }
                                } else if let Some(url) = table_url(table) {
                                    push_repo_url(&mut urls, &url)?;
                                } else if let Some(enabled) =
                                    table.get("enabled").and_then(toml::Value::as_bool)
                                {
                                    if enabled {
                                        bail!("repository `{name}` is missing a `url`");
                                    }
                                } else {
                                    bail!("repository `{name}` is missing a `url`");
                                }
                            }
                            _ => bail!("repository `{name}` must be a URL string or table"),
                        }
                    }
                }
            }
        }

        let normalized_central = normalize_url(CENTRAL_REPOSITORY);
        if central_first && include_central {
            urls.retain(|u| u != &normalized_central);
            urls.insert(0, normalized_central.clone());
        }
        if include_central && !urls.iter().any(|u| u == &normalized_central) {
            urls.push(normalized_central);
        }
        let mut seen = HashSet::new();
        urls.retain(|url| seen.insert(url.clone()));
        if urls.is_empty() {
            bail!("no repositories configured");
        }
        Ok(urls)
    }

    pub(crate) fn main_dependencies(&self) -> Result<Vec<NormalizedDependency>> {
        Self::section_dependencies(&self.dependencies, "dependencies")
    }

    pub(crate) fn dev_dependencies(&self) -> Result<Vec<NormalizedDependency>> {
        Self::section_dependencies(&self.dev_dependencies, "dev-dependencies")
    }

    pub(crate) fn build_dependencies(&self) -> Result<Vec<NormalizedDependency>> {
        Self::section_dependencies(&self.build_dependencies, "build-dependencies")
    }

    pub(crate) fn annotation_processors(&self) -> Result<Vec<NormalizedDependency>> {
        Self::section_dependencies(&self.annotation_processors, "annotation-processors")
    }

    fn section_dependencies(
        map: &BTreeMap<String, DependencySpec>,
        section: &str,
    ) -> Result<Vec<NormalizedDependency>> {
        let mut result = Vec::with_capacity(map.len());
        for (key, spec) in map {
            result.push(normalize_dependency(key, spec, section)?);
        }
        Ok(result)
    }

    pub(crate) fn lib_name(&self) -> &str {
        self.lib
            .as_ref()
            .and_then(|lib| lib.name.as_deref())
            .unwrap_or(&self.package.name)
    }

    pub(crate) fn main_source_roots(&self, project_dir: &Path) -> Vec<std::path::PathBuf> {
        let lib = self.lib.as_ref();
        let mut configured: Vec<String> = Vec::new();
        if let Some(lib) = lib {
            if let Some(path) = &lib.path {
                configured.push(path.clone());
            }
            configured.extend(lib.paths.iter().cloned());
        }
        if configured.is_empty() {
            configured.push("src/main/java".to_owned());
        }
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn main_resource_roots(&self, project_dir: &Path) -> Vec<std::path::PathBuf> {
        let configured = self
            .lib
            .as_ref()
            .and_then(|lib| lib.resources.clone())
            .unwrap_or_else(|| vec!["src/main/resources".to_owned()]);
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn test_source_roots(&self, project_dir: &Path) -> Vec<std::path::PathBuf> {
        let mut configured: Vec<String> = Vec::new();
        if let Some(path) = &self.test.path {
            configured.push(path.clone());
        }
        configured.extend(self.test.paths.iter().cloned());
        if configured.is_empty() {
            configured.push("src/test/java".to_owned());
        }
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn test_resource_roots(&self, project_dir: &Path) -> Vec<std::path::PathBuf> {
        let configured = self
            .test
            .resources
            .clone()
            .unwrap_or_else(|| vec!["src/test/resources".to_owned()]);
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum RepositoriesSpec {
    Url(String),
    List(Vec<toml::Value>),
    Map(BTreeMap<String, toml::Value>),
}

fn table_url(table: &toml::Table) -> Option<String> {
    table
        .get("url")
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
}

fn push_repo_url(urls: &mut Vec<String>, raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("repository URL must not be empty");
    }
    let resolved = if trimmed == "central" || trimmed == "mavenCentral" {
        CENTRAL_REPOSITORY.to_owned()
    } else {
        trimmed.to_owned()
    };
    if !(resolved.starts_with("http://")
        || resolved.starts_with("https://")
        || resolved.starts_with("file://"))
    {
        bail!("unsupported repository URL `{trimmed}`: expected http://, https://, or file://");
    }
    urls.push(normalize_url(&resolved));
    Ok(())
}

pub(crate) fn normalize_url(url: &str) -> String {
    url.trim_end_matches('/').to_owned()
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct LibConfig {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default, alias = "source-dirs", alias = "source_dirs")]
    paths: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_or_vec")]
    resources: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct BinConfig {
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(
        default,
        alias = "main-class",
        alias = "main_class",
        alias = "mainClass"
    )]
    pub(crate) main_class: Option<String>,
    #[serde(default)]
    pub(crate) path: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct BuildConfig {
    #[serde(default)]
    release: Option<String>,
    #[serde(default, alias = "javac-args", alias = "javac_args", alias = "args")]
    pub(crate) javac_args: Vec<String>,
    #[serde(default)]
    pub(crate) encoding: Option<String>,
    #[serde(default)]
    pub(crate) parameters: Option<bool>,
    #[serde(
        default,
        alias = "main-class",
        alias = "main_class",
        alias = "mainClass"
    )]
    pub(crate) main_class: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct TestConfig {
    #[serde(default)]
    path: Option<String>,
    #[serde(default, alias = "source-dirs", alias = "source_dirs")]
    paths: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_or_vec")]
    resources: Option<Vec<String>>,
}

fn deserialize_optional_string_or_vec<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrVec {
        One(String),
        Many(Vec<String>),
    }

    Option::<StringOrVec>::deserialize(deserializer).map(|value| match value {
        None => None,
        Some(StringOrVec::One(value)) => Some(vec![value]),
        Some(StringOrVec::Many(values)) => Some(values),
    })
}

#[allow(clippy::too_many_lines)]
fn normalize_dependency(
    key: &str,
    spec: &DependencySpec,
    section: &str,
) -> Result<NormalizedDependency> {
    let key = key.trim();
    let (key_group, key_artifact, key_version) = parse_dependency_key(key);

    let (version, group, artifact, scope, classifier, kind, excludes, transitive, force, path) =
        match spec {
            DependencySpec::Version(version) => (
                Some(version.trim().to_owned()),
                key_group,
                key_artifact,
                None,
                None,
                None,
                Vec::new(),
                true,
                false,
                None,
            ),
            DependencySpec::Table(table) => {
                if table.workspace {
                    bail!(
                        "dependency `{key}` in [{section}] inherits from workspace.dependencies, but no workspace root was found"
                    );
                }
                let version = table
                    .version
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .or(key_version);
                let group = table
                    .group
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .or(key_group);
                let artifact = if let Some(artifact) = table
                    .artifact
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                {
                    Some(artifact.to_owned())
                } else if key.contains(':') {
                    key_artifact
                } else {
                    Some(key.to_owned())
                };
                (
                    version,
                    group,
                    artifact,
                    table.scope.clone(),
                    table.classifier.clone(),
                    table.kind.clone(),
                    table.excludes.clone(),
                    table.transitive.unwrap_or(true),
                    table.force,
                    table
                        .path
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_owned),
                )
            }
        };

    let (group, artifact) = match (group, artifact) {
        (Some(group), Some(artifact)) => (group, artifact),
        (None, Some(artifact)) => {
            if let Some((alias_group, alias_artifact)) = lookup_alias(&artifact) {
                (alias_group.to_owned(), alias_artifact.to_owned())
            } else {
                (artifact.clone(), artifact)
            }
        }
        (Some(group), None) => (group, key.to_owned()),
        (None, None) => {
            bail!("dependency `{key}` in [{section}] is missing a group and artifact");
        }
    };

    if group.is_empty() || artifact.is_empty() {
        bail!("dependency `{key}` in [{section}] has an empty group or artifact");
    }
    if group.contains([':', '/', '\\']) || artifact.contains([':', '/', '\\']) {
        bail!("dependency `{key}` in [{section}] has an invalid Maven coordinate");
    }
    if let Some(version) = &version {
        if version.is_empty() {
            bail!("dependency `{key}` in [{section}] has an empty version");
        }
    }
    if path.is_none() && version.is_none() {
        bail!("dependency `{key}` in [{section}] is missing a version");
    }

    let mut exclusions = Vec::with_capacity(excludes.len());
    for exclusion in excludes {
        exclusions.push(normalize_exclusion(&exclusion)?);
    }

    Ok(NormalizedDependency {
        group,
        artifact,
        version,
        scope,
        classifier,
        kind,
        exclusions,
        transitive,
        force,
        path,
    })
}

fn parse_dependency_key(key: &str) -> (Option<String>, Option<String>, Option<String>) {
    let mut parts = key.split(':').map(str::trim);
    let first = parts.next().unwrap_or_default();
    let second = parts.next();
    let third = parts.next();
    match (second, third) {
        (Some(artifact), Some(version)) if !artifact.is_empty() && !version.is_empty() => (
            Some(first.to_owned()),
            Some(artifact.to_owned()),
            Some(version.to_owned()),
        ),
        (Some(artifact), _) if !artifact.is_empty() => {
            (Some(first.to_owned()), Some(artifact.to_owned()), None)
        }
        _ => (None, Some(first.to_owned()), None),
    }
}

fn normalize_exclusion(exclusion: &ExclusionSpec) -> Result<Exclusion> {
    match exclusion {
        ExclusionSpec::Text(text) => {
            let text = text.trim();
            if text.is_empty() {
                bail!("exclusion must not be empty");
            }
            if let Some((group, artifact)) = text.split_once(':') {
                let group = group.trim();
                let artifact = artifact.trim();
                if group.is_empty() && artifact.is_empty() {
                    bail!("exclusion `{text}` is not valid");
                }
                Ok(Exclusion {
                    group: if group.is_empty() {
                        "*".to_owned()
                    } else {
                        group.to_owned()
                    },
                    artifact: if artifact.is_empty() {
                        "*".to_owned()
                    } else {
                        artifact.to_owned()
                    },
                })
            } else {
                Ok(Exclusion {
                    group: text.to_owned(),
                    artifact: "*".to_owned(),
                })
            }
        }
        ExclusionSpec::Table { group, artifact } => {
            let group = group.as_deref().map_or("*", str::trim);
            let artifact = artifact.as_deref().map_or("*", str::trim);
            if group.is_empty() && artifact.is_empty() {
                bail!("exclusion table must specify a group or artifact");
            }
            Ok(Exclusion {
                group: if group.is_empty() {
                    "*".to_owned()
                } else {
                    group.to_owned()
                },
                artifact: if artifact.is_empty() {
                    "*".to_owned()
                } else {
                    artifact.to_owned()
                },
            })
        }
    }
}

fn apply_workspace_defaults(root: &mut toml::Table, defaults: &WorkspaceDefaults) -> Result<()> {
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

pub(crate) fn lookup_alias(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "guava" => Some(("com.google.guava", "guava")),
        "gson" => Some(("com.google.code.gson", "gson")),
        "junit" => Some(("junit", "junit")),
        "junit-jupiter" => Some(("org.junit.jupiter", "junit-jupiter")),
        "junit-jupiter-api" => Some(("org.junit.jupiter", "junit-jupiter-api")),
        "junit-jupiter-engine" => Some(("org.junit.jupiter", "junit-jupiter-engine")),
        "commons-lang3" => Some(("org.apache.commons", "commons-lang3")),
        "commons-io" => Some(("commons-io", "commons-io")),
        "commons-codec" => Some(("commons-codec", "commons-codec")),
        "commons-logging" => Some(("commons-logging", "commons-logging")),
        "commons-compress" => Some(("org.apache.commons", "commons-compress")),
        "commons-collections4" => Some(("org.apache.commons", "commons-collections4")),
        "jackson-databind" => Some(("com.fasterxml.jackson.core", "jackson-databind")),
        "jackson-core" => Some(("com.fasterxml.jackson.core", "jackson-core")),
        "jackson-annotations" => Some(("com.fasterxml.jackson.core", "jackson-annotations")),
        "jackson-datatype-jsr310" => {
            Some(("com.fasterxml.jackson.datatype", "jackson-datatype-jsr310"))
        }
        "slf4j-api" => Some(("org.slf4j", "slf4j-api")),
        "slf4j-simple" => Some(("org.slf4j", "slf4j-simple")),
        "log4j-api" => Some(("org.apache.logging.log4j", "log4j-api")),
        "log4j-core" => Some(("org.apache.logging.log4j", "log4j-core")),
        "spring-boot-starter-web" => Some(("org.springframework.boot", "spring-boot-starter-web")),
        "spring-boot-starter" => Some(("org.springframework.boot", "spring-boot-starter")),
        "spring-boot-dependencies" => {
            Some(("org.springframework.boot", "spring-boot-dependencies"))
        }
        "spring-core" => Some(("org.springframework", "spring-core")),
        "spring-context" => Some(("org.springframework", "spring-context")),
        "spring-webmvc" => Some(("org.springframework", "spring-webmvc")),
        "okhttp" => Some(("com.squareup.okhttp3", "okhttp")),
        "retrofit" => Some(("com.squareup.retrofit2", "retrofit")),
        "lombok" => Some(("org.projectlombok", "lombok")),
        "h2" => Some(("com.h2database", "h2")),
        "postgresql" => Some(("org.postgresql", "postgresql")),
        "mysql-connector-j" => Some(("com.mysql", "mysql-connector-j")),
        "sqlite-jdbc" => Some(("org.xerial", "sqlite-jdbc")),
        "junit-platform-console-standalone" => {
            Some(("org.junit.platform", "junit-platform-console-standalone"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_style_manifest_and_dependency_forms() {
        let text = r#"
[package]
name = "demo"
version = "0.1.0"
edition = "2021"
main-class = "demo.Main"
authors = ["Ada Lovelace"]

[dependencies]
"com.google.guava:guava" = "33.4.0-jre"
gson = { version = "2.11.0" }
custom = { group = "com.example", artifact = "custom", version = "1.0.0", scope = "runtime", exclude = ["bad:dep", { group = "other", artifact = "*" }], transitive = false, classifier = "linux-x86_64" }

[dev-dependencies]
junit = "4.13.2"

[build-dependencies]
lombok = "1.18.48"

[repositories]
local = "file:///tmp/m2"
central = false
"#;
        let manifest: Manifest = toml::from_str(text).expect("manifest should parse");
        manifest.validate().expect("manifest should validate");
        assert_eq!(manifest.package.name, "demo");
        assert_eq!(
            manifest
                .package
                .java_release(&manifest.build)
                .unwrap()
                .as_deref(),
            Some("17")
        );
        let deps = manifest.main_dependencies().unwrap();
        assert_eq!(deps.len(), 3);
        let guava = deps.iter().find(|dep| dep.artifact == "guava").unwrap();
        assert_eq!(guava.group, "com.google.guava");
        assert_eq!(guava.version.as_deref(), Some("33.4.0-jre"));
        let gson = deps.iter().find(|dep| dep.artifact == "gson").unwrap();
        assert_eq!(gson.group, "com.google.code.gson");
        let custom = deps.iter().find(|dep| dep.artifact == "custom").unwrap();
        assert_eq!(custom.group, "com.example");
        assert_eq!(custom.scope.as_deref(), Some("runtime"));
        assert!(!custom.transitive);
        assert_eq!(custom.classifier.as_deref(), Some("linux-x86_64"));
        assert_eq!(custom.exclusions.len(), 2);
        assert!(custom.exclusions[0].matches("bad", "dep"));
        assert!(custom.exclusions[1].matches("other", "anything"));
        assert_eq!(manifest.dev_dependencies().unwrap().len(), 1);
        assert_eq!(manifest.build_dependencies().unwrap().len(), 1);
        assert_eq!(manifest.repository_urls().unwrap(), vec!["file:///tmp/m2"]);
        assert_eq!(
            manifest.main_source_roots(Path::new("/tmp/demo")),
            vec![Path::new("/tmp/demo/src/main/java")]
        );
    }

    #[test]
    fn defaults_to_maven_central_and_maps_rust_edition_years() {
        let text = r#"
[package]
name = "demo"
version = "0.1.0"
edition = "2024"
"#;
        let manifest: Manifest = toml::from_str(text).unwrap();
        assert_eq!(
            manifest
                .package
                .java_release(&manifest.build)
                .unwrap()
                .as_deref(),
            Some("21")
        );
        assert_eq!(
            manifest.repository_urls().unwrap(),
            vec![CENTRAL_REPOSITORY.to_owned()]
        );
        assert!(manifest.main_dependencies().unwrap().is_empty());
    }

    #[test]
    fn rejects_invalid_java_edition() {
        let text = r#"
[package]
name = "demo"
version = "0.1.0"
edition = "latest"
"#;
        let manifest: Manifest = toml::from_str(text).unwrap();
        assert!(manifest.package.java_release(&manifest.build).is_err());
    }
}
