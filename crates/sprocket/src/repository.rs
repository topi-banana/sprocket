use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use indicatif::ProgressBar;
use sha2::{Digest, Sha256};

use crate::manifest::normalize_url;
use crate::ui::Ui;
use crate::version::{is_dynamic_requirement, select_version};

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
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(30))
            .timeout_read(Duration::from_secs(120))
            .timeout_write(Duration::from_secs(30))
            .build();
        let cache_root = sprocket_home().join("registry");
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

    pub(crate) fn artifact_rel_path(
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

    pub(crate) fn cache_path(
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

    pub(crate) fn ensure_artifact(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
        show_progress: bool,
    ) -> Result<CachedFile> {
        let rel_path = Self::artifact_rel_path(group, artifact, version, classifier, extension);
        let cached_path = self.cache_root.join(&rel_path);
        if cached_path.is_file() {
            let repository = read_sidecar(&cached_path)
                .unwrap_or_else(|| self.repositories.first().cloned().unwrap_or_default());
            return Ok(CachedFile {
                path: cached_path,
                repository,
            });
        }
        let label = format!("{artifact}-{version}.{extension}");
        let result = self.fetch_into_cache(
            &rel_path,
            &cached_path,
            Some(label.as_str()),
            if show_progress { Some(extension) } else { None },
        )?;
        match result {
            Some(file) => Ok(file),
            None => bail!(
                "failed to find `{group}:{artifact}:{version}` in configured repositories ({})",
                self.repositories.join(", ")
            ),
        }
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
        self.fetch_into_cache(&rel_path, &cached_path, None, None)
    }

    fn fetch_into_cache(
        &self,
        rel_path: &str,
        cached_path: &Path,
        label: Option<&str>,
        progress_kind: Option<&str>,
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
                last_error = Some(anyhow!(
                    "failed to download `{}`\n\nCaused by:\n  attempting to make an HTTP request, but --offline was specified",
                    label.unwrap_or(rel_path)
                ));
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

    fn download_http(
        &self,
        url: &str,
        cached_path: &Path,
        label: Option<&str>,
        show_progress: bool,
    ) -> Result<DownloadOutcome> {
        let mut last_error = None;
        for attempt in 0..3 {
            match self.agent.get(url).call() {
                Ok(response) => {
                    let length = response
                        .header("Content-Length")
                        .and_then(|value| value.parse::<u64>().ok());
                    if let Some(parent) = cached_path.parent() {
                        std::fs::create_dir_all(parent).with_context(|| {
                            format!("failed to create cache directory `{}`", parent.display())
                        })?;
                    }
                    let temp_path = cached_path.with_extension("part");
                    let mut file = std::fs::File::create(&temp_path)
                        .with_context(|| format!("failed to create `{}`", temp_path.display()))?;
                    let bar = if show_progress {
                        let message = label.unwrap_or(url);
                        Some(self.ui.progress_bar(length.unwrap_or(0), message))
                    } else {
                        None
                    };
                    let reader = response.into_reader();
                    let mut reader = ProgressReader::new(reader, bar.clone());
                    let copy_result = std::io::copy(&mut reader, &mut file);
                    if let Some(bar) = &bar {
                        bar.finish_and_clear();
                    }
                    if let Err(error) = copy_result {
                        let _ = std::fs::remove_file(&temp_path);
                        last_error = Some(anyhow!("failed to download `{url}`: {error}"));
                        if attempt < 2 {
                            std::thread::sleep(Duration::from_millis(250 * (attempt + 1)));
                            continue;
                        }
                        break;
                    }
                    file.flush().ok();
                    drop(file);
                    std::fs::rename(&temp_path, cached_path).with_context(|| {
                        format!(
                            "failed to move downloaded file to `{}`",
                            cached_path.display()
                        )
                    })?;
                    return Ok(DownloadOutcome::Downloaded);
                }
                Err(ureq::Error::Status(404, _)) => return Ok(DownloadOutcome::NotFound),
                Err(ureq::Error::Status(status, _)) if (500..600).contains(&status) => {
                    last_error = Some(anyhow!("server returned HTTP {status} for `{url}`"));
                    if attempt < 2 {
                        std::thread::sleep(Duration::from_millis(250 * (attempt + 1)));
                    }
                }
                Err(ureq::Error::Status(status, _)) => {
                    return Err(anyhow!("failed to download `{url}`: HTTP {status}"));
                }
                Err(error) => {
                    last_error = Some(anyhow!("failed to download `{url}`: {error}"));
                    if attempt < 2 {
                        std::thread::sleep(Duration::from_millis(250 * (attempt + 1)));
                    }
                }
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow!("failed to download `{url}`")))
    }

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

    fn fetch_metadata_versions(&self, group: &str, artifact: &str) -> Result<Vec<String>> {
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
                    "failed to resolve dynamic version for `{group}:{artifact}` while offline: metadata is not cached"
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

    pub(crate) fn source_for_cached(
        &self,
        group: &str,
        artifact: &str,
        version: &str,
        classifier: Option<&str>,
        extension: &str,
    ) -> Option<String> {
        let path = self.cache_path(group, artifact, version, classifier, extension);
        read_sidecar(&path).or_else(|| self.repositories.first().cloned())
    }
}

enum DownloadOutcome {
    Downloaded,
    NotFound,
}

struct ProgressReader<R> {
    inner: R,
    bar: Option<ProgressBar>,
}

impl<R> ProgressReader<R> {
    const fn new(inner: R, bar: Option<ProgressBar>) -> Self {
        Self { inner, bar }
    }
}

impl<R: Read> Read for ProgressReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let count = self.inner.read(buf)?;
        if let Some(bar) = &self.bar {
            bar.inc(count as u64);
        }
        Ok(count)
    }
}

fn source_sidecar_path(path: &Path) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_os_string();
    name.push(".source");
    PathBuf::from(name)
}

fn read_sidecar(path: &Path) -> Option<String> {
    std::fs::read_to_string(source_sidecar_path(path))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn write_sidecar(path: &Path, repository: &str) -> Result<()> {
    std::fs::write(source_sidecar_path(path), repository)
        .with_context(|| format!("failed to write cache metadata for `{}`", path.display()))
}

fn maven_local_repository() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SPROCKET_MAVEN_LOCAL_REPO") {
        let path = PathBuf::from(path);
        return path.is_dir().then_some(path);
    }
    dirs::home_dir()
        .map(|home| home.join(".m2/repository"))
        .filter(|path| path.is_dir())
}

fn copy_local_artifact(local: &Path, cached_path: &Path, repository: &str) -> Result<()> {
    if let Some(parent) = cached_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory `{}`", parent.display()))?;
    }
    std::fs::copy(local, cached_path)
        .with_context(|| format!("failed to copy `{}` into cache", local.display()))?;
    write_sidecar(cached_path, repository)
}

pub(crate) fn sprocket_home() -> PathBuf {
    if let Some(home) = std::env::var_os("SPROCKET_HOME") {
        return PathBuf::from(home);
    }
    dirs::home_dir().map_or_else(|| PathBuf::from(".sprocket"), |home| home.join(".sprocket"))
}

pub(crate) fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("failed to open `{}`", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .with_context(|| format!("failed to read `{}`", path.display()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub(crate) fn parse_metadata_versions(xml: &str) -> Result<Vec<String>> {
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

pub(crate) fn artifact_details(
    kind: &str,
    classifier: Option<&str>,
) -> Option<(String, Option<String>)> {
    let kind = kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "pom" => None,
        "" | "jar" | "bundle" | "maven-plugin" | "ejb" | "ejb-client" | "jmod"
        | "eclipse-plugin" | "orbit" => Some((
            "jar".to_owned(),
            classifier.filter(|c| !c.is_empty()).map(str::to_owned),
        )),
        "test-jar" => Some((
            "jar".to_owned(),
            Some(
                classifier
                    .filter(|c| !c.is_empty())
                    .unwrap_or("tests")
                    .to_owned(),
            ),
        )),
        "war" => Some((
            "war".to_owned(),
            classifier.filter(|c| !c.is_empty()).map(str::to_owned),
        )),
        other => Some((
            other.to_owned(),
            classifier.filter(|c| !c.is_empty()).map(str::to_owned),
        )),
    }
}

pub(crate) fn packaging_artifact(packaging: &str) -> Option<(String, Option<String>)> {
    artifact_details(packaging, None)
}
