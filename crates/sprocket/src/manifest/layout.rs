use std::path::{Path, PathBuf};

use super::Manifest;

impl Manifest {
    pub(crate) fn lib_name(&self) -> &str {
        self.lib
            .as_ref()
            .and_then(|lib| lib.name.as_deref())
            .unwrap_or(&self.package.name)
    }

    pub(crate) fn main_source_roots(&self, project_dir: &Path) -> Vec<PathBuf> {
        let lib = self.lib.as_ref();
        let mut configured: Vec<String> = Vec::new();
        if let Some(lib) = lib {
            if let Some(path) = &lib.path {
                configured.push(path.clone());
            }
            configured.extend(lib.paths.iter().cloned());
        }
        if configured.is_empty() {
            configured.push("src/main/java".to_owned());
        }
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn main_resource_roots(&self, project_dir: &Path) -> Vec<PathBuf> {
        let configured = self
            .lib
            .as_ref()
            .and_then(|lib| lib.resources.clone())
            .unwrap_or_else(|| vec!["src/main/resources".to_owned()]);
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn test_source_roots(&self, project_dir: &Path) -> Vec<PathBuf> {
        let mut configured: Vec<String> = Vec::new();
        if let Some(path) = &self.test.path {
            configured.push(path.clone());
        }
        configured.extend(self.test.paths.iter().cloned());
        if configured.is_empty() {
            configured.push("src/test/java".to_owned());
        }
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn test_resource_roots(&self, project_dir: &Path) -> Vec<PathBuf> {
        let configured = self
            .test
            .resources
            .clone()
            .unwrap_or_else(|| vec!["src/test/resources".to_owned()]);
        configured
            .into_iter()
            .map(|path| project_dir.join(path))
            .collect()
    }

    pub(crate) fn build_script_path(&self, project_dir: &Path) -> Option<PathBuf> {
        self.build
            .script
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(|path| project_dir.join(path))
    }
}
