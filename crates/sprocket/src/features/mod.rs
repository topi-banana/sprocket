mod effective;
mod propagate;
mod resolve;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

pub(crate) use effective::{effective_features, validate_manifest_features};
pub(crate) use resolve::resolve_features;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FeatureOptions {
    /// Raw `--features` arguments. Each argument may be comma or space separated.
    pub(crate) features: Vec<String>,
    pub(crate) all_features: bool,
    pub(crate) no_default_features: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MemberFeatures {
    enabled: BTreeSet<String>,
    optional_dependencies: BTreeSet<String>,
}

impl MemberFeatures {
    pub(crate) fn names(&self) -> Vec<String> {
        self.enabled.iter().cloned().collect()
    }

    pub(crate) fn dependency_enabled(&self, key: &str, optional: bool) -> bool {
        !optional || self.optional_dependencies.contains(key)
    }
}

#[derive(Debug, Clone)]
struct DependencyEdge {
    key: String,
    optional: bool,
    target: Option<usize>,
    features: Vec<String>,
    default_features: bool,
}

#[derive(Debug, Clone)]
struct MemberFeatureData {
    features: BTreeMap<String, Vec<String>>,
    deps: Vec<DependencyEdge>,
}

impl MemberFeatureData {
    fn has_feature(&self, feature: &str) -> bool {
        self.features.contains_key(feature)
    }

    fn dependency_is_optional(&self, key: &str) -> bool {
        self.deps
            .iter()
            .any(|dependency| dependency.optional && dependency.key == key)
    }
}
