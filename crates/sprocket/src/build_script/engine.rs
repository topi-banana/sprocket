use std::path::Path;

use anyhow::Result;

use crate::ui::Ui;

use super::output::BuildScriptOutput;

/// An engine capable of executing a build script for a Sprocket package.
///
/// Implementations own all language-specific details (parsing, host bindings,
/// diagnostics). The build pipeline only depends on this trait and on
/// [`BuildScriptOutput`], so additional languages can be added without touching
/// compilation or packaging.
pub(crate) trait BuildScriptEngine: Send + Sync {
    fn language(&self) -> &'static str;
    fn extensions(&self) -> &'static [&'static str];
    fn run(&self, request: &BuildScriptRequest<'_>) -> Result<BuildScriptOutput>;
}

pub(crate) struct BuildScriptRequest<'a> {
    pub(crate) script_path: &'a Path,
    pub(crate) project_root: &'a Path,
    pub(crate) out_dir: &'a Path,
    pub(crate) cache_dir: &'a Path,
    pub(crate) package_name: &'a str,
    pub(crate) package_version: &'a str,
    pub(crate) profile: &'a str,
    pub(crate) features: &'a [String],
    pub(crate) offline: bool,
    pub(crate) ui: Ui,
}
