use anyhow::{Result, bail};
use serde::Deserialize;

use super::config::BuildConfig;

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) edition: Option<String>,
    #[serde(
        default,
        alias = "java-version",
        alias = "java",
        alias = "java_version"
    )]
    java_version: Option<String>,
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) license: Option<String>,
    #[serde(default)]
    pub(crate) authors: Vec<String>,
    #[serde(default)]
    pub(crate) repository: Option<String>,
    #[serde(default)]
    pub(crate) homepage: Option<String>,
    #[serde(default)]
    pub(crate) documentation: Option<String>,
    #[serde(default)]
    pub(crate) readme: Option<String>,
    #[serde(default)]
    pub(crate) keywords: Vec<String>,
    #[serde(default)]
    pub(crate) categories: Vec<String>,
    #[serde(default)]
    pub(crate) publish: Option<bool>,
    #[serde(
        default,
        alias = "main-class",
        alias = "main_class",
        alias = "mainClass",
        alias = "main"
    )]
    pub(crate) main_class: Option<String>,
}

impl Package {
    pub(crate) fn java_release(&self, build: &BuildConfig) -> Result<Option<String>> {
        let raw = build
            .release
            .as_deref()
            .or(self.java_version.as_deref())
            .or(self.edition.as_deref());
        raw.map(parse_java_release).transpose()
    }
}

fn parse_java_release(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let mapped = match trimmed {
        "2015" | "1.8" | "8" => "8",
        "2018" => "11",
        "2021" => "17",
        "2024" => "21",
        other => other,
    };
    if mapped.is_empty() || !mapped.chars().all(|c| c.is_ascii_digit()) {
        bail!(
            "invalid Java edition `{raw}`: expected a Java release such as \"8\", \"11\", \"17\", or \"21\""
        );
    }
    Ok(mapped.to_owned())
}
