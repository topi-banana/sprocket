use serde::Deserialize;

use super::exclusion::{Exclusion, ExclusionSpec};

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum DependencySpec {
    Version(String),
    Table(DependencyTable),
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct DependencyTable {
    #[serde(default)]
    pub(super) version: Option<String>,
    #[serde(default)]
    pub(super) group: Option<String>,
    #[serde(default, alias = "name")]
    pub(super) artifact: Option<String>,
    #[serde(default)]
    pub(super) scope: Option<String>,
    #[serde(default)]
    pub(super) classifier: Option<String>,
    #[serde(default, rename = "type", alias = "packaging")]
    pub(super) kind: Option<String>,
    #[serde(default, alias = "exclusions", alias = "exclude")]
    pub(super) excludes: Vec<ExclusionSpec>,
    #[serde(default)]
    pub(super) transitive: Option<bool>,
    #[serde(default)]
    pub(super) force: bool,
    #[serde(default)]
    pub(super) optional: bool,
    #[serde(default)]
    pub(super) features: Vec<String>,
    #[serde(default, rename = "default-features", alias = "default_features")]
    pub(super) default_features: Option<bool>,
    #[serde(default)]
    pub(super) path: Option<String>,
    #[serde(default)]
    pub(super) workspace: bool,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub(crate) struct NormalizedDependency {
    pub(crate) key: String,
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: Option<String>,
    pub(crate) scope: Option<String>,
    pub(crate) classifier: Option<String>,
    pub(crate) kind: Option<String>,
    pub(crate) exclusions: Vec<Exclusion>,
    pub(crate) transitive: bool,
    pub(crate) force: bool,
    pub(crate) optional: bool,
    pub(crate) features: Vec<String>,
    pub(crate) default_features: bool,
    pub(crate) path: Option<String>,
}
