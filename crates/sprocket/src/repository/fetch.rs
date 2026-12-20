use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use super::CachedFile;
use super::RepositoryClient;
use super::http::DownloadOutcome;
use super::storage::{copy_local_artifact, maven_local_repository, read_sidecar, write_sidecar};

impl RepositoryClient {
    pub(crate) fn ensure_artifact(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
        show_progress: bool,
    ) -> Result<CachedFile> {
        match self.resolve_artifact(
            group,
            artifact,
            version,
            classifier,
            extension,
            show_progress,
            false,
        )? {
            Some(file) => Ok(file),
            None => bail!(
                "failed to find `{group}:{artifact}:{version}` in configured repositories ({})",
                self.repositories.join(", ")
            ),
        }
    }

    pub(crate) fn find_artifact(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
        show_progress: bool,
    ) -> Result<Option<CachedFile>> {
        self.resolve_artifact(
            group,
            artifact,
            version,
            classifier,
            extension,
            show_progress,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_artifact(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
        show_progress: bool,
        optional: bool,
    ) -> Result<Option<CachedFile>> {
        let rel_path = Self::artifact_rel_path(group, artifact, version, classifier, extension);
        let cached_path = self.cache_root.join(&rel_path);
        if cached_path.is_file() {
            let repository = read_sidecar(&cached_path)
                .unwrap_or_else(|| self.repositories.first().cloned().unwrap_or_default());
            return Ok(Some(CachedFile {
                path: cached_path,
                repository,
            }));
        }
        let label = format!("{artifact}-{version}.{extension}");
        self.fetch_into_cache(
            &rel_path,
            &cached_path,
            Some(label.as_str()),
            if show_progress { Some(extension) } else { None },
            optional,
        )
    }

    pub(crate) fn fetch_pom(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<Option<CachedFile>> {
        let rel_path = Self::artifact_rel_path(group, artifact, version, None, "pom");
        let cached_path = self.cache_root.join(&rel_path);
        if cached_path.is_file() {
            let repository = read_sidecar(&cached_path)
                .unwrap_or_else(|| self.repositories.first().cloned().unwrap_or_default());
            return Ok(Some(CachedFile {
                path: cached_path,
                repository,
            }));
        }
        self.fetch_into_cache(&rel_path, &cached_path, None, None, false)
    }

    fn fetch_into_cache(
        &self,
        rel_path: &str,
        cached_path: &Path,
        label: Option<&str>,
        progress_kind: Option<&str>,
        optional: bool,
    ) -> Result<Option<CachedFile>> {
        if let Some(local_repo) = maven_local_repository() {
            let local = local_repo.join(rel_path);
            if local.is_file() {
                let repository = format!("file://{}", local_repo.display());
                copy_local_artifact(&local, cached_path, &repository)?;
                return Ok(Some(CachedFile {
                    path: cached_path.to_path_buf(),
                    repository,
                }));
            }
        }
        let repositories = self.repositories.clone();
        let mut last_error: Option<anyhow::Error> = None;
        for repository in &repositories {
            let source_url = format!("{repository}/{rel_path}");
            if let Some(local_path) = repository.strip_prefix("file://") {
                let local = Path::new(local_path).join(rel_path);
                if local.is_file() {
                    if let Some(parent) = cached_path.parent() {
                        std::fs::create_dir_all(parent).with_context(|| {
                            format!("failed to create cache directory `{}`", parent.display())
                        })?;
                    }
                    std::fs::copy(&local, cached_path).with_context(|| {
                        format!("failed to copy `{}` into cache", local.display())
                    })?;
                    write_sidecar(cached_path, repository)?;
                    return Ok(Some(CachedFile {
                        path: cached_path.to_path_buf(),
                        repository: repository.clone(),
                    }));
                }
                continue;
            }
            if self.offline {
                if !optional {
                    last_error = Some(anyhow!(
                        "failed to download `{}`\n\nCaused by:\n  attempting to make an HTTP request, but --offline was specified",
                        label.unwrap_or(rel_path)
                    ));
                }
                continue;
            }
            match self.download_http(&source_url, cached_path, label, progress_kind.is_some()) {
                Ok(DownloadOutcome::Downloaded) => {
                    write_sidecar(cached_path, repository)?;
                    return Ok(Some(CachedFile {
                        path: cached_path.to_path_buf(),
                        repository: repository.clone(),
                    }));
                }
                Ok(DownloadOutcome::NotFound) => {}
                Err(error) => {
                    last_error = Some(error);
                }
            }
        }
        if let Some(error) = last_error {
            return Err(error);
        }
        Ok(None)
    }
}
