mod aliases;
mod config;
mod dependency;
mod exclusion;
mod layout;
mod normalize;
mod package;
mod repositories;
#[cfg(test)]
mod tests;
mod workspace_defaults;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub(crate) use aliases::lookup_alias;
pub(crate) use dependency::{DependencySpec, NormalizedDependency};
pub(crate) use exclusion::Exclusion;
pub(crate) use package::Package;
pub(crate) use repositories::{CENTRAL_REPOSITORY, normalize_url};
pub(crate) use workspace_defaults::{WorkspaceDefaults, WorkspaceSection};

use config::{BinConfig, BuildConfig, LibConfig, TestConfig};
use normalize::normalize_dependency;
use workspace_defaults::apply_workspace_defaults;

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
    repositories: Option<repositories::RepositoriesSpec>,
    #[serde(default)]
    lib: Option<LibConfig>,
    #[serde(default)]
    pub(crate) bin: Vec<BinConfig>,
    #[serde(default)]
    pub(crate) build: BuildConfig,
    #[serde(default)]
    test: TestConfig,
    #[serde(default)]
    pub(crate) features: BTreeMap<String, Vec<String>>,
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
        crate::features::validate_manifest_features(self)?;
        Ok(())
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
}
