use std::collections::{BTreeMap, HashSet};

use anyhow::{Result, bail};
use serde::Deserialize;

use super::Manifest;

pub(crate) const CENTRAL_REPOSITORY: &str = "https://repo1.maven.org/maven2";

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum RepositoriesSpec {
    Url(String),
    List(Vec<toml::Value>),
    Map(BTreeMap<String, toml::Value>),
}

impl Manifest {
    pub(crate) fn repository_urls(&self) -> Result<Vec<String>> {
        Self::repository_urls_from_spec(self.repositories.as_ref())
    }

    fn repository_urls_from_spec(spec: Option<&RepositoriesSpec>) -> Result<Vec<String>> {
        let mut urls: Vec<String> = Vec::new();
        let mut include_central = true;
        let mut central_first = false;

        if let Some(spec) = spec {
            match spec {
                RepositoriesSpec::Url(url) => push_repo_url(&mut urls, url)?,
                RepositoriesSpec::List(items) => {
                    for item in items {
                        match item {
                            toml::Value::String(url) => push_repo_url(&mut urls, url)?,
                            toml::Value::Table(table) => {
                                if let Some(url) = table_url(table) {
                                    push_repo_url(&mut urls, &url)?;
                                } else if let Some(name) =
                                    table.get("name").and_then(toml::Value::as_str)
                                {
                                    bail!("repository `{name}` is missing a `url`");
                                } else {
                                    bail!("repository entry is missing a `url`");
                                }
                            }
                            _ => bail!("repository entries must be URLs or tables with a `url`"),
                        }
                    }
                }
                RepositoriesSpec::Map(map) => {
                    for (name, value) in map {
                        match value {
                            toml::Value::Boolean(enabled) => {
                                if name == "central" {
                                    include_central = *enabled;
                                    if *enabled {
                                        central_first = true;
                                    }
                                } else if *enabled {
                                    bail!(
                                        "repository `{name}` must be a URL string or table with `url`"
                                    );
                                }
                            }
                            toml::Value::String(url) => push_repo_url(&mut urls, url)?,
                            toml::Value::Table(table) => {
                                if name == "central" {
                                    if let Some(enabled) =
                                        table.get("enabled").and_then(toml::Value::as_bool)
                                    {
                                        include_central = enabled;
                                        if enabled {
                                            central_first = true;
                                        }
                                    }
                                    if let Some(url) = table_url(table) {
                                        push_repo_url(&mut urls, &url)?;
                                    }
                                } else if let Some(url) = table_url(table) {
                                    push_repo_url(&mut urls, &url)?;
                                } else if let Some(enabled) =
                                    table.get("enabled").and_then(toml::Value::as_bool)
                                {
                                    if enabled {
                                        bail!("repository `{name}` is missing a `url`");
                                    }
                                } else {
                                    bail!("repository `{name}` is missing a `url`");
                                }
                            }
                            _ => bail!("repository `{name}` must be a URL string or table"),
                        }
                    }
                }
            }
        }

        let normalized_central = normalize_url(CENTRAL_REPOSITORY);
        if central_first && include_central {
            urls.retain(|u| u != &normalized_central);
            urls.insert(0, normalized_central.clone());
        }
        if include_central && !urls.iter().any(|u| u == &normalized_central) {
            urls.push(normalized_central);
        }
        let mut seen = HashSet::new();
        urls.retain(|url| seen.insert(url.clone()));
        if urls.is_empty() {
            bail!("no repositories configured");
        }
        Ok(urls)
    }
}

fn table_url(table: &toml::Table) -> Option<String> {
    table
        .get("url")
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
}

fn push_repo_url(urls: &mut Vec<String>, raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("repository URL must not be empty");
    }
    let resolved = if trimmed == "central" || trimmed == "mavenCentral" {
        CENTRAL_REPOSITORY.to_owned()
    } else {
        trimmed.to_owned()
    };
    if !(resolved.starts_with("http://")
        || resolved.starts_with("https://")
        || resolved.starts_with("file://"))
    {
        bail!("unsupported repository URL `{trimmed}`: expected http://, https://, or file://");
    }
    urls.push(normalize_url(&resolved));
    Ok(())
}

pub(crate) fn normalize_url(url: &str) -> String {
    url.trim_end_matches('/').to_owned()
}
