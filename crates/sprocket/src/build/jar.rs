use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use walkdir::WalkDir;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

pub(super) fn create_jar(
    classes_dir: &Path,
    jar_path: &Path,
    main_class: Option<&str>,
    embed_jars: &[PathBuf],
    manifest_attributes: &BTreeMap<String, String>,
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
    let manifest = jar_manifest(main_class, manifest_attributes)?;
    zip.start_file("META-INF/MANIFEST.MF", options)
        .context("failed to write jar manifest")?;
    zip.write_all(manifest.as_bytes())
        .context("failed to write jar manifest")?;

    let mut written: BTreeSet<String> = BTreeSet::new();
    written.insert("META-INF/MANIFEST.MF".to_owned());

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
        if !written.insert(relative.clone()) {
            continue;
        }
        zip.start_file(&relative, options)
            .context("failed to add file to jar")?;
        let bytes =
            std::fs::read(&path).with_context(|| format!("failed to read `{}`", path.display()))?;
        zip.write_all(&bytes)
            .with_context(|| format!("failed to write `{}` to jar", path.display()))?;
    }

    for embed in embed_jars {
        let file = File::open(embed)
            .with_context(|| format!("failed to open embedded jar `{}`", embed.display()))?;
        let mut archive = zip::ZipArchive::new(file)
            .with_context(|| format!("failed to read embedded jar `{}`", embed.display()))?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).with_context(|| {
                format!("failed to read entry {index} from `{}`", embed.display())
            })?;
            if entry.is_dir() {
                continue;
            }
            let Some(relative) = entry.enclosed_name() else {
                continue;
            };
            let name = relative.to_string_lossy().replace('\\', "/");
            if should_skip_embedded_entry(&name) || written.contains(&name) {
                continue;
            }
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .with_context(|| format!("failed to read `{name}` from `{}`", embed.display()))?;
            zip.start_file(&name, options)
                .context("failed to add embedded entry to jar")?;
            zip.write_all(&bytes)
                .with_context(|| format!("failed to write `{name}` to jar"))?;
            written.insert(name);
        }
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

fn should_skip_embedded_entry(name: &str) -> bool {
    if name.eq_ignore_ascii_case("META-INF/MANIFEST.MF") {
        return true;
    }
    let upper = name.to_ascii_uppercase();
    if !upper.starts_with("META-INF/") {
        return false;
    }
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("SF")
                || extension.eq_ignore_ascii_case("DSA")
                || extension.eq_ignore_ascii_case("RSA")
        })
        || name
            .get(.."META-INF/SIG-".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("META-INF/SIG-"))
}

fn jar_manifest(main_class: Option<&str>, attributes: &BTreeMap<String, String>) -> Result<String> {
    let mut entries: BTreeMap<String, String> = BTreeMap::new();
    entries.insert("Manifest-Version".to_owned(), "1.0".to_owned());
    entries.insert(
        "Created-By".to_owned(),
        format!("Sprocket {}", env!("CARGO_PKG_VERSION")),
    );
    if let Some(main_class) = main_class {
        entries.insert("Main-Class".to_owned(), main_class.to_owned());
    }
    for (key, value) in attributes {
        if key.trim().is_empty() || key.contains([':', '\r', '\n']) {
            bail!("invalid jar manifest attribute name `{key}`");
        }
        if value.contains(['\r', '\n']) {
            bail!("jar manifest attribute `{key}` contains a newline");
        }
        entries.insert(key.clone(), value.clone());
    }

    let mut out = String::new();
    let mut manifest_version = None;
    for (key, value) in entries {
        if key == "Manifest-Version" {
            manifest_version = Some((key, value));
        } else {
            push_manifest_line(&mut out, &key, &value);
        }
    }
    let mut final_out = String::new();
    if let Some((key, value)) = manifest_version {
        push_manifest_line(&mut final_out, &key, &value);
    }
    final_out.push_str(&out);
    final_out.push_str("\r\n");
    Ok(final_out)
}

fn push_manifest_line(out: &mut String, key: &str, value: &str) {
    let line = format!("{key}: {value}");
    let wrapped = wrap_manifest_line(&line);
    out.push_str(&wrapped);
}

fn wrap_manifest_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::new();
    let mut index = 0;
    let mut first = true;
    while index < bytes.len() {
        let max = if first { 70 } else { 69 };
        let end = (index + max).min(bytes.len());
        let mut split = end;
        while split > index && !line.is_char_boundary(split) {
            split -= 1;
        }
        if split == index {
            split = end;
        }
        if !first {
            out.push(' ');
        }
        out.push_str(&line[index..split]);
        out.push_str("\r\n");
        index = split;
        first = false;
    }
    if bytes.is_empty() {
        out.push_str("\r\n");
    }
    out
}
