use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct BuildScriptOutput {
    #[serde(default)]
    pub(crate) source_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) resource_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) classpath: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) embed_jars: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) manifest: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) rerun_if_changed: Vec<PathBuf>,
}
