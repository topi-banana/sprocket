mod artifact;
mod fetch;
mod hash;
mod http;
mod metadata;
mod storage;

use std::path::PathBuf;
use std::time::Duration;

use crate::manifest::normalize_url;
use crate::paths::sprocket_home;
use crate::ui::Ui;

pub(crate) use artifact::{artifact_details, is_pom_packaging, packaging_artifact};
pub(crate) use hash::sha256_file;

#[derive(Debug, Clone)]
pub(crate) struct CachedFile {
    pub(crate) path: PathBuf,
    pub(crate) repository: String,
}

#[derive(Debug, Clone)]
pub(crate) struct RepositoryClient {
    cache_root: PathBuf,
    repositories: Vec<String>,
    offline: bool,
    ui: Ui,
    agent: ureq::Agent,
}

impl RepositoryClient {
    pub(crate) fn new(repositories: Vec<String>, offline: bool, ui: Ui) -> Self {
        Self::with_cache_root(sprocket_home().join("registry"), repositories, offline, ui)
    }

    fn with_cache_root(
        cache_root: PathBuf,
        repositories: Vec<String>,
        offline: bool,
        ui: Ui,
    ) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(30))
            .timeout_read(Duration::from_secs(120))
            .timeout_write(Duration::from_secs(30))
            .build();
        Self {
            cache_root,
            repositories: repositories
                .into_iter()
                .map(|repository| normalize_url(&repository))
                .collect(),
            offline,
            ui,
            agent,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(cache_root: PathBuf, repositories: Vec<String>, ui: Ui) -> Self {
        Self::with_cache_root(cache_root, repositories, false, ui)
    }

    fn artifact_rel_path(
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
    ) -> String {
        let group_path = group.replace('.', "/");
        let file_name = match classifier.filter(|value| !value.is_empty()) {
            Some(classifier) => format!("{artifact}-{version}-{classifier}.{extension}"),
            None => format!("{artifact}-{version}.{extension}"),
        };
        format!("{group_path}/{artifact}/{version}/{file_name}")
    }

    fn cache_path(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
    ) -> PathBuf {
        self.cache_root.join(Self::artifact_rel_path(
            group, artifact, version, classifier, extension,
        ))
    }

    pub(crate) fn source_for_cached(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
    ) -> Option<String> {
        let path = self.cache_path(group, artifact, version, classifier, extension);
        storage::read_sidecar(&path).or_else(|| self.repositories.first().cloned())
    }
}
