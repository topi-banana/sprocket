use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::version::{is_dynamic_requirement, select_version};

use super::RepositoryClient;
use super::http::DownloadOutcome;
use super::storage::{copy_local_artifact, maven_local_repository, write_sidecar};

impl RepositoryClient {
    pub(crate) fn resolve_version_requirement(
        &self,
        group: &str,
        artifact: &str,
        requirement: &str,
    ) -> Result<String> {
        let requirement = requirement.trim();
        if !is_dynamic_requirement(requirement) {
            return Ok(requirement.to_owned());
        }
        let versions = self.fetch_metadata_versions(group, artifact)?;
        select_version(requirement, &versions).with_context(|| {
            format!(
                "no version of `{group}:{artifact}` matches requirement `{requirement}` (available: {})",
                summarize_versions(&versions)
            )
        })
    }

    pub(crate) fn fetch_metadata_versions(
        &self,
        group: &str,
        artifact: &str,
    ) -> Result<Vec<String>> {
        let group_path = group.replace('.', "/");
        let rel_path = format!("{group_path}/{artifact}/maven-metadata.xml");
        let cache_path = self.cache_root.join(&rel_path);
        let mut fetched = false;
        let repositories = self.repositories.clone();
        for repository in &repositories {
            let source_url = format!("{repository}/{rel_path}");
            if let Some(local_path) = repository.strip_prefix("file://") {
                let local = Path::new(local_path).join(&rel_path);
                if local.is_file() {
                    if let Some(parent) = cache_path.parent() {
                        std::fs::create_dir_all(parent).ok();
                    }
                    let _ = std::fs::copy(&local, &cache_path);
                    write_sidecar(&cache_path, repository)?;
                    fetched = true;
                    break;
                }
                continue;
            }
            if self.offline {
                continue;
            }
            match self.download_http(&source_url, &cache_path, None, false) {
                Ok(DownloadOutcome::Downloaded) => {
                    write_sidecar(&cache_path, repository)?;
                    fetched = true;
                    break;
                }
                Ok(DownloadOutcome::NotFound) | Err(_) => {}
            }
        }
        if !fetched
            && !cache_path.is_file()
            && let Some(local_repo) = maven_local_repository()
        {
            let local = local_repo.join(&rel_path);
            if local.is_file() {
                let repository = format!("file://{}", local_repo.display());
                copy_local_artifact(&local, &cache_path, &repository)?;
                fetched = true;
            }
        }
        if !fetched && !cache_path.is_file() {
            if self.offline {
                bail!(
                    "failed to fetch maven-metadata.xml for `{group}:{artifact}` while offline: metadata is not cached"
                );
            }
            bail!(
                "failed to fetch maven-metadata.xml for `{group}:{artifact}` from configured repositories"
            );
        }
        let xml = std::fs::read_to_string(&cache_path)
            .with_context(|| format!("failed to read metadata `{}`", cache_path.display()))?;
        parse_metadata_versions(&xml)
    }
}

fn parse_metadata_versions(xml: &str) -> Result<Vec<String>> {
    let document = roxmltree::Document::parse(xml).context("invalid maven-metadata.xml")?;
    let root = document.root_element();
    let mut versions = Vec::new();
    if let Some(versioning) = child_named(root, "versioning") {
        if let Some(list) = child_named(versioning, "versions") {
            for version in list
                .children()
                .filter(|child| child.is_element() && child.tag_name().name() == "version")
            {
                if let Some(text) = version.text() {
                    let text = text.trim();
                    if !text.is_empty() {
                        versions.push(text.to_owned());
                    }
                }
            }
        }
        if versions.is_empty() {
            for tag in ["release", "latest"] {
                if let Some(value) = child_named(versioning, tag).and_then(|node| node.text()) {
                    let value = value.trim();
                    if !value.is_empty() {
                        versions.push(value.to_owned());
                    }
                }
            }
        }
    }
    if versions.is_empty() {
        bail!("maven-metadata.xml contains no versions");
    }
    Ok(versions)
}

fn child_named<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'input>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

fn summarize_versions(versions: &[String]) -> String {
    let mut sorted = versions.to_vec();
    sorted.sort_by(|a, b| crate::version::compare_versions(a, b));
    let total = sorted.len();
    if total > 8 {
        format!("{} ...", sorted[total - 8..].join(", "))
    } else {
        sorted.join(", ")
    }
}
