use std::path::Path;

use anyhow::{Context, Result};

use super::TestFramework;

pub(super) fn discover_test_class(path: &Path) -> Result<Option<(String, TestFramework)>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read test source `{}`", path.display()))?;
    let is_test = text.contains("@Test")
        || text.contains("org.junit.Test")
        || text.contains("org.junit.jupiter.api.Test")
        || text.contains("@ParameterizedTest")
        || text.contains("@RepeatedTest")
        || text.contains("@TestFactory")
        || text.contains("@TestTemplate")
        || text.contains("extends TestCase");
    if !is_test {
        return Ok(None);
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned();
    if stem.is_empty() || stem == "package-info" || stem == "module-info" {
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
    }
    let fqcn = match package {
        Some(package) => format!("{package}.{stem}"),
        None => stem,
    };
    let framework = if text.contains("org.junit.jupiter")
        || text.contains("@ParameterizedTest")
        || text.contains("@RepeatedTest")
        || text.contains("@TestFactory")
        || text.contains("@TestTemplate")
    {
        TestFramework::Junit5
    } else {
        TestFramework::Junit4
    };
    Ok(Some((fqcn, framework)))
}
