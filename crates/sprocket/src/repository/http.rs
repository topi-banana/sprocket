use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use indicatif::ProgressBar;

use super::RepositoryClient;

pub(super) enum DownloadOutcome {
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

impl RepositoryClient {
    pub(super) fn download_http(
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
}
