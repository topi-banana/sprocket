use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::classpath::Classpaths;
use crate::resolver::Resolution;

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct BuildFlags {
    pub(crate) release: bool,
    pub(crate) offline: bool,
    pub(crate) locked: bool,
    pub(crate) check_only: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct BuildResult {
    pub(crate) profile_dir: PathBuf,
    pub(crate) classes_dir: PathBuf,
    pub(crate) jar_path: PathBuf,
    pub(crate) classpaths: Classpaths,
    pub(crate) fresh: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct WorkspaceBuild {
    pub(crate) resolution: Resolution,
    pub(crate) results: BTreeMap<String, BuildResult>,
    pub(crate) artifacts: BTreeMap<String, PathBuf>,
}
