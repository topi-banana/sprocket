use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use walkdir::WalkDir;

pub(super) fn extract(archive: &Path, destination: &Path) -> Result<()> {
    let name = archive
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let lowercase = name.to_ascii_lowercase();
    if lowercase.strip_suffix(".tar.gz").is_some() || lowercase.strip_suffix(".tgz").is_some() {
        extract_tar_gz(archive, destination)
    } else if lowercase.strip_suffix(".zip").is_some() {
        extract_zip(archive, destination)
    } else {
        bail!("unsupported JDK archive format `{name}`")
    }
}

fn extract_tar_gz(archive: &Path, destination: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)
        .with_context(|| format!("failed to open `{}`", archive.display()))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    tar.unpack(destination).with_context(|| {
        format!(
            "failed to extract `{}` into `{}`",
            archive.display(),
            destination.display()
        )
    })
}

fn extract_zip(archive: &Path, destination: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)
        .with_context(|| format!("failed to open `{}`", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file)
        .with_context(|| format!("failed to read zip archive `{}`", archive.display()))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .with_context(|| format!("failed to read entry {index} of `{}`", archive.display()))?;
        let Some(relative) = entry.enclosed_name() else {
            bail!(
                "JDK archive `{}` contains an invalid path",
                archive.display()
            );
        };
        let out_path = destination.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .with_context(|| format!("failed to create `{}`", out_path.display()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create `{}`", parent.display()))?;
        }
        let mut out = std::fs::File::create(&out_path)
            .with_context(|| format!("failed to create `{}`", out_path.display()))?;
        std::io::copy(&mut entry, &mut out)
            .with_context(|| format!("failed to extract `{}`", out_path.display()))?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode))
                .with_context(|| {
                    format!("failed to set permissions on `{}`", out_path.display())
                })?;
        }
    }
    Ok(())
}

pub(super) fn locate_jdk_root(extracted: &Path) -> Result<PathBuf> {
    let javac = format!("javac{}", std::env::consts::EXE_SUFFIX);
    let java = format!("java{}", std::env::consts::EXE_SUFFIX);
    for entry in WalkDir::new(extracted)
        .min_depth(0)
        .max_depth(4)
        .follow_links(false)
        .sort_by_file_name()
    {
        let entry = entry.with_context(|| format!("failed to walk `{}`", extracted.display()))?;
        if !entry.file_type().is_dir() {
            continue;
        }
        let bin = entry.path().join("bin");
        if bin.join(&javac).is_file() && bin.join(&java).is_file() {
            return Ok(entry.path().to_path_buf());
        }
    }
    bail!("downloaded JDK archive does not contain `bin/javac`")
}
