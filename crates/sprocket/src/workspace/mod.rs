mod defaults;
mod discover;
mod glob;
mod members;
mod root;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};

use crate::build::Project;

pub(crate) use glob::matches_member_pattern;

#[derive(Debug, Clone)]
pub(crate) struct Workspace {
    pub(crate) root: PathBuf,
    pub(crate) manifest_path: PathBuf,
    pub(crate) target_dir: PathBuf,
    pub(crate) lock_path: PathBuf,
    pub(crate) members: Vec<Project>,
    pub(crate) default_members: Vec<usize>,
    pub(crate) current_member: Option<usize>,
    pub(crate) has_workspace_manifest: bool,
    pub(crate) repositories: Vec<String>,
}

impl Workspace {
    pub(crate) fn discover(
        manifest_path: Option<&Path>,
        target_dir: Option<&Path>,
    ) -> Result<Self> {
        discover::discover(manifest_path, target_dir)
    }

    pub(crate) fn member_by_name(&self, name: &str) -> Option<&Project> {
        self.members
            .iter()
            .find(|member| member.manifest.package.name == name)
    }

    pub(crate) fn member_index_by_name(&self, name: &str) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.manifest.package.name == name)
    }

    pub(crate) fn select_members(
        &self,
        packages: &[String],
        workspace_flag: bool,
    ) -> Result<Vec<usize>> {
        if workspace_flag && !packages.is_empty() {
            bail!("`--workspace` cannot be used together with `--package`");
        }
        if !packages.is_empty() {
            let mut selected = Vec::new();
            for package in packages {
                let index = self.member_index_by_name(package).ok_or_else(|| {
                    anyhow!(
                        "package ID specification `{package}` did not match any package in workspace `{}`",
                        self.root.display()
                    )
                })?;
                if !selected.contains(&index) {
                    selected.push(index);
                }
            }
            selected.sort_unstable();
            return Ok(selected);
        }
        if workspace_flag {
            return Ok((0..self.members.len()).collect());
        }
        if let Some(current) = self.current_member {
            return Ok(vec![current]);
        }
        if !self.default_members.is_empty() {
            return Ok(self.default_members.clone());
        }
        Ok((0..self.members.len()).collect())
    }
}
