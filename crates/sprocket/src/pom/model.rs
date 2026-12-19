use std::collections::BTreeMap;

use crate::manifest::Exclusion;

#[derive(Debug, Clone, Default)]
pub(crate) struct RawPom {
    pub(crate) group_id: Option<String>,
    pub(crate) artifact_id: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) packaging: Option<String>,
    pub(crate) parent: Option<ParentRef>,
    pub(crate) properties: BTreeMap<String, String>,
    pub(crate) dependency_management: Vec<RawDependency>,
    pub(crate) dependencies: Vec<RawDependency>,
    pub(crate) relocation: Option<RawRelocation>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParentRef {
    pub(crate) group_id: String,
    pub(crate) artifact_id: String,
    pub(crate) version: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RawDependency {
    pub(super) group_id: Option<String>,
    pub(super) artifact_id: Option<String>,
    pub(super) version: Option<String>,
    pub(super) scope: Option<String>,
    pub(super) kind: Option<String>,
    pub(super) classifier: Option<String>,
    pub(super) optional: Option<String>,
    pub(super) exclusions: Vec<RawExclusion>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RawExclusion {
    pub(super) group_id: Option<String>,
    pub(super) artifact_id: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct RawRelocation {
    pub(super) group_id: Option<String>,
    pub(super) artifact_id: Option<String>,
    pub(super) version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MavenScope {
    Compile,
    Runtime,
    Test,
    Provided,
    System,
    Import,
}

impl MavenScope {
    pub(super) fn parse(raw: Option<&str>) -> Self {
        match raw
            .map_or("compile", str::trim)
            .to_ascii_lowercase()
            .as_str()
        {
            "runtime" => Self::Runtime,
            "test" => Self::Test,
            "provided" => Self::Provided,
            "system" => Self::System,
            "import" => Self::Import,
            _ => Self::Compile,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Dependency {
    pub(crate) group_id: String,
    pub(crate) artifact_id: String,
    pub(crate) version: String,
    pub(crate) scope: MavenScope,
    pub(crate) kind: String,
    pub(crate) classifier: Option<String>,
    pub(crate) optional: bool,
    pub(crate) exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ManagedEntry {
    pub(super) version: Option<String>,
    pub(super) scope: Option<MavenScope>,
    pub(super) kind: Option<String>,
    pub(super) classifier: Option<String>,
    pub(super) optional: bool,
    pub(super) exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone)]
pub(crate) struct EffectivePom {
    pub(super) group_id: String,
    pub(super) artifact_id: String,
    pub(super) version: String,
    pub(crate) packaging: String,
    pub(super) properties: BTreeMap<String, String>,
    pub(super) managed: BTreeMap<(String, String), ManagedEntry>,
    pub(crate) dependencies: Vec<Dependency>,
    pub(crate) relocation: Option<(String, String, String)>,
}
