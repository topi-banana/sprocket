use std::path::PathBuf;

use anyhow::Result;

use crate::manifest::Manifest;

use super::files::{collect_files, collect_resource_files};

const PROFILE_DEV: &str = "debug";
const PROFILE_RELEASE: &str = "release";

#[derive(Debug, Clone)]
pub(crate) struct Project {
    pub(crate) root: PathBuf,
    pub(crate) manifest_path: PathBuf,
    pub(crate) manifest: Manifest,
    pub(super) target_dir: PathBuf,
    pub(crate) repositories: Vec<String>,
    pub(crate) namespaced: bool,
}

impl Project {
    #[allow(clippy::too_many_arguments)]
    pub(crate) const fn new_member(
        root: PathBuf,
        manifest_path: PathBuf,
        manifest: Manifest,
        target_dir: PathBuf,
        namespaced: bool,
    ) -> Self {
        Self {
            root,
            manifest_path,
            manifest,
            target_dir,
            repositories: Vec::new(),
            namespaced,
        }
    }

    pub(super) fn global_profile_dir(&self, release: bool) -> PathBuf {
        self.target_dir.join(if release {
            PROFILE_RELEASE
        } else {
            PROFILE_DEV
        })
    }

    pub(crate) fn work_dir(&self, release: bool) -> PathBuf {
        let profile_dir = self.global_profile_dir(release);
        if self.namespaced {
            profile_dir.join(&self.manifest.package.name)
        } else {
            profile_dir
        }
    }

    pub(super) fn main_source_files(&self) -> Result<Vec<PathBuf>> {
        collect_files(&self.manifest.main_source_roots(&self.root), &["java"])
    }

    pub(super) fn main_resource_files(&self) -> Result<Vec<(PathBuf, PathBuf)>> {
        collect_resource_files(&self.manifest.main_resource_roots(&self.root))
    }

    pub(crate) fn test_source_files(&self) -> Result<Vec<PathBuf>> {
        collect_files(&self.manifest.test_source_roots(&self.root), &["java"])
    }

    pub(crate) fn test_resource_files(&self) -> Result<Vec<(PathBuf, PathBuf)>> {
        collect_resource_files(&self.manifest.test_resource_roots(&self.root))
    }
}
