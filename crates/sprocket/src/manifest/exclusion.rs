use anyhow::{Result, bail};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum ExclusionSpec {
    Text(String),
    Table {
        #[serde(default)]
        group: Option<String>,
        #[serde(default, alias = "module", alias = "name")]
        artifact: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Exclusion {
    pub(crate) group: String,
    pub(crate) artifact: String,
}

impl Exclusion {
    pub(crate) fn matches(&self, group: &str, artifact: &str) -> bool {
        let group_matches = self.group == "*" || self.group == group;
        let artifact_matches = self.artifact == "*" || self.artifact == artifact;
        group_matches && artifact_matches
    }
}

pub(super) fn normalize_exclusion(exclusion: &ExclusionSpec) -> Result<Exclusion> {
    match exclusion {
        ExclusionSpec::Text(text) => {
            let text = text.trim();
            if text.is_empty() {
                bail!("exclusion must not be empty");
            }
            if let Some((group, artifact)) = text.split_once(':') {
                let group = group.trim();
                let artifact = artifact.trim();
                if group.is_empty() && artifact.is_empty() {
                    bail!("exclusion `{text}` is not valid");
                }
                Ok(Exclusion {
                    group: if group.is_empty() {
                        "*".to_owned()
                    } else {
                        group.to_owned()
                    },
                    artifact: if artifact.is_empty() {
                        "*".to_owned()
                    } else {
                        artifact.to_owned()
                    },
                })
            } else {
                Ok(Exclusion {
                    group: text.to_owned(),
                    artifact: "*".to_owned(),
                })
            }
        }
        ExclusionSpec::Table { group, artifact } => {
            let group = group.as_deref().map_or("*", str::trim);
            let artifact = artifact.as_deref().map_or("*", str::trim);
            if group.is_empty() && artifact.is_empty() {
                bail!("exclusion table must specify a group or artifact");
            }
            Ok(Exclusion {
                group: if group.is_empty() {
                    "*".to_owned()
                } else {
                    group.to_owned()
                },
                artifact: if artifact.is_empty() {
                    "*".to_owned()
                } else {
                    artifact.to_owned()
                },
            })
        }
    }
}
