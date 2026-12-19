use std::path::Path;

use anyhow::{Context, Result};

pub(super) fn detect_main_in_file(path: &Path) -> Result<Option<(Option<String>, String)>> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read `{}`", path.display()))?;
    if !contains_main_method(&text) {
        return Ok(None);
    }
    let class = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned();
    if class.is_empty() || class == "package-info" || class == "module-info" {
        return Ok(None);
    }
    let mut package = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("package ") {
            let name = rest.split(';').next().unwrap_or("").trim();
            if !name.is_empty() {
                package = Some(name.to_owned());
            }
            break;
        }
        if !trimmed.starts_with("import ")
            && !trimmed.starts_with("//")
            && !trimmed.starts_with("/*")
        {
            break;
        }
    }
    Ok(Some((package, class)))
}

pub(super) fn join_class_name(package: Option<&str>, class: &str) -> String {
    match package {
        Some(package) if !package.is_empty() => format!("{package}.{class}"),
        _ => class.to_owned(),
    }
}

fn contains_main_method(text: &str) -> bool {
    let no_block_comments = strip_block_comments(text);
    let lines: Vec<&str> = no_block_comments
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect();
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("main") {
            continue;
        }
        let window = lines[index..lines.len().min(index + 4)].join(" ");
        let compact: String = window.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.contains("publicstaticvoidmain(") || compact.contains("staticpublicvoidmain(") {
            return true;
        }
    }
    false
}

fn strip_block_comments(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut in_string = false;
    let mut in_char = false;
    while index < bytes.len() {
        if !in_string
            && !in_char
            && index + 1 < bytes.len()
            && bytes[index] == b'/'
            && bytes[index + 1] == b'*'
        {
            index += 2;
            while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/') {
                if bytes[index] == b'\n' {
                    result.push('\n');
                }
                index += 1;
            }
            index = (index + 2).min(bytes.len());
            continue;
        }
        let ch = bytes[index] as char;
        if ch == '"' && !in_char {
            in_string = !in_string;
        } else if ch == '\'' && !in_string {
            in_char = !in_char;
        } else if ch == '\\' && (in_string || in_char) {
            result.push(ch);
            index += 1;
            if index < bytes.len() {
                result.push(bytes[index] as char);
            }
            index += 1;
            continue;
        }
        result.push(ch);
        index += 1;
    }
    result
}
