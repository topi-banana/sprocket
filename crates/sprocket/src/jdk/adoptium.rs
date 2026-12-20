use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use indicatif::ProgressBar;
use serde::Deserialize;

use crate::ui::Ui;

const API_BASE: &str = "https://api.adoptium.net";

#[derive(Debug, Clone)]
pub(super) struct Release {
    pub(super) name: String,
    pub(super) openjdk_version: Option<String>,
    pub(super) link: String,
    pub(super) archive_name: String,
    pub(super) checksum: String,
    pub(super) size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
    #[serde(rename = "release_name")]
    release: String,
    #[serde(default)]
    version: Option<AdoptiumVersion>,
}

#[derive(Debug, Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}

#[derive(Debug, Deserialize)]
struct AdoptiumPackage {
    checksum: String,
    link: String,
    name: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct AdoptiumVersion {
    #[serde(default)]
    openjdk_version: Option<String>,
}

struct ProgressReader<R> {
    inner: R,
    bar: ProgressBar,
}

impl<R: Read> Read for ProgressReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let count = self.inner.read(buf)?;
        self.bar.inc(count as u64);
        Ok(count)
    }
}

fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(concat!("sprocket/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(30))
        .build()
}

fn adoptium_os() -> Result<&'static str> {
    match std::env::consts::OS {
        "linux" => Ok("linux"),
        "macos" => Ok("mac"),
        "windows" => Ok("windows"),
        other => bail!("unsupported operating system `{other}` for JDK downloads"),
    }
}

fn adoptium_arch() -> Result<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("x64"),
        "aarch64" => Ok("aarch64"),
        "x86" => Ok("x86"),
        "arm" => Ok("arm"),
        "powerpc64" => Ok("ppc64le"),
        "s390x" => Ok("s390x"),
        "riscv64" => Ok("riscv64"),
        other => bail!("unsupported architecture `{other}` for JDK downloads"),
    }
}

pub(super) fn fetch_release(version: &str) -> Result<Release> {
    let os = adoptium_os()?;
    let arch = adoptium_arch()?;
    let url = format!(
        "{API_BASE}/v3/assets/latest/{version}/hotspot?architecture={arch}&image_type=jdk&os={os}&vendor=eclipse"
    );
    let agent = build_agent();
    let response = match agent.get(&url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => {
            bail!("no Temurin JDK {version} release is available for {os}/{arch}");
        }
        Err(ureq::Error::Status(status, _)) => {
            bail!("failed to query Adoptium API for JDK {version}: HTTP {status}");
        }
        Err(error) => {
            return Err(anyhow!(
                "failed to query Adoptium API for JDK {version}: {error}"
            ));
        }
    };
    let mut body = String::new();
    response
        .into_reader()
        .take(8 * 1024 * 1024)
        .read_to_string(&mut body)
        .context("failed to read Adoptium API response")?;
    let assets: Vec<AdoptiumAsset> = serde_json::from_str(&body)
        .with_context(|| format!("failed to parse Adoptium API response from `{url}`"))?;
    let asset = assets
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no Temurin JDK {version} release is available for {os}/{arch}"))?;
    let package = asset.binary.package;
    let openjdk_version = asset.version.and_then(|version| version.openjdk_version);
    Ok(Release {
        name: asset.release,
        openjdk_version,
        link: package.link,
        archive_name: package.name,
        checksum: package.checksum,
        size: package.size,
    })
}

pub(super) fn download_archive(release: &Release, destination: &Path, ui: Ui) -> Result<()> {
    let agent = build_agent();
    let mut last_error = None;
    for attempt in 0..3 {
        match agent.get(&release.link).call() {
            Ok(response) => {
                let content_length = response
                    .header("Content-Length")
                    .and_then(|value| value.parse::<u64>().ok());
                let total = content_length.or(release.size);
                match stream_to_file(response, destination, total, &release.archive_name, ui) {
                    Ok(()) => return Ok(()),
                    Err(error) => {
                        let _ = std::fs::remove_file(destination);
                        last_error = Some(error);
                        if attempt < 2 {
                            std::thread::sleep(Duration::from_millis(250 * (attempt + 1)));
                        }
                    }
                }
            }
            Err(ureq::Error::Status(404, _)) => {
                bail!("failed to download `{}`: HTTP 404", release.link);
            }
            Err(ureq::Error::Status(status, _)) if (500..600).contains(&status) => {
                last_error = Some(anyhow!(
                    "failed to download `{}`: HTTP {status}",
                    release.link
                ));
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(250 * (attempt + 1)));
                }
            }
            Err(ureq::Error::Status(status, _)) => {
                bail!("failed to download `{}`: HTTP {status}", release.link);
            }
            Err(error) => {
                last_error = Some(anyhow!("failed to download `{}`: {error}", release.link));
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(250 * (attempt + 1)));
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow!("failed to download `{}`", release.link)))
}

fn stream_to_file(
    response: ureq::Response,
    destination: &Path,
    total: Option<u64>,
    label: &str,
    ui: Ui,
) -> Result<()> {
    let mut part_name: OsString = destination.as_os_str().to_os_string();
    part_name.push(".part");
    let part_path = PathBuf::from(part_name);
    let mut file = std::fs::File::create(&part_path)
        .with_context(|| format!("failed to create `{}`", part_path.display()))?;
    let bar = ui.progress_bar(total.unwrap_or(0), label);
    let mut reader = ProgressReader {
        inner: response.into_reader(),
        bar: bar.clone(),
    };
    let copy_result = std::io::copy(&mut reader, &mut file).and_then(|_copied| file.flush());
    drop(file);
    bar.finish_and_clear();
    if let Err(error) = copy_result {
        let _ = std::fs::remove_file(&part_path);
        return Err(anyhow!("failed to download `{label}`: {error}"));
    }
    std::fs::rename(&part_path, destination).with_context(|| {
        format!(
            "failed to move downloaded JDK to `{}`",
            destination.display()
        )
    })
}
