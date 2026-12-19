use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use walkdir::WalkDir;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

pub(super) fn create_jar(
    classes_dir: &Path,
    jar_path: &Path,
    main_class: Option<&str>,
) -> Result<()> {
    if let Some(parent) = jar_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create output directory `{}`", parent.display()))?;
    }
    let temp_path = jar_path.with_extension("jar.part");
    let file = std::fs::File::create(&temp_path)
        .with_context(|| format!("failed to create `{}`", temp_path.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let manifest = jar_manifest(main_class);
    zip.start_file("META-INF/MANIFEST.MF", options)
        .context("failed to write jar manifest")?;
    zip.write_all(manifest.as_bytes())
        .context("failed to write jar manifest")?;

    let mut files = Vec::new();
    if classes_dir.is_dir() {
        for entry in WalkDir::new(classes_dir)
            .follow_links(false)
            .sort_by_file_name()
        {
            let entry =
                entry.with_context(|| format!("failed to walk `{}`", classes_dir.display()))?;
            if entry.file_type().is_file() {
                files.push(entry.path().to_path_buf());
            }
        }
    }
    for path in files {
        let relative = path
            .strip_prefix(classes_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if relative.eq_ignore_ascii_case("META-INF/MANIFEST.MF") {
            continue;
        }
        zip.start_file(relative, options)
            .context("failed to add file to jar")?;
        let bytes =
            std::fs::read(&path).with_context(|| format!("failed to read `{}`", path.display()))?;
        zip.write_all(&bytes)
            .with_context(|| format!("failed to write `{}` to jar", path.display()))?;
    }
    zip.finish().context("failed to finish jar")?;
    std::fs::rename(&temp_path, jar_path).with_context(|| {
        format!(
            "failed to move jar `{}` to `{}`",
            temp_path.display(),
            jar_path.display()
        )
    })?;
    Ok(())
}

fn jar_manifest(main_class: Option<&str>) -> String {
    let mut lines = vec!["Manifest-Version: 1.0".to_owned()];
    if let Some(main_class) = main_class {
        lines.push(format!("Main-Class: {main_class}"));
    }
    lines.push(format!(
        "Created-By: Sprocket {}",
        env!("CARGO_PKG_VERSION")
    ));
    let mut out = String::new();
    for line in lines {
        let bytes = line.as_bytes();
        let mut index = 0;
        let mut first = true;
        while index < bytes.len() {
            let max = if first { 70 } else { 69 };
            let end = (index + max).min(bytes.len());
            if !first {
                out.push(' ');
            }
            out.push_str(&String::from_utf8_lossy(&bytes[index..end]));
            out.push_str("\r\n");
            index = end;
            first = false;
        }
    }
    out.push_str("\r\n");
    out
}
