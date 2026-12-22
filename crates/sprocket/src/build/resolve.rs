use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::features::FeatureOptions;
use crate::lockfile::Lockfile;
use crate::resolver::{Resolution, ResolveOptions, collect_member_requirements, resolve_workspace};
use crate::ui::Ui;
use crate::workspace::Workspace;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ResolveFlags {
    pub(crate) offline: bool,
    pub(crate) locked: bool,
    pub(crate) update: bool,
}

pub(crate) fn resolve_workspace_project(
    workspace: &Workspace,
    flags: ResolveFlags,
    feature_options: &FeatureOptions,
    selected: &[usize],
    ui: Ui,
    write_lock: bool,
) -> Result<Resolution> {
    let existing = Lockfile::load(&workspace.lock_path)?;
    if flags.locked
        && let Some(existing) = &existing
    {
        validate_locked(workspace, existing)?;
    }
    let resolution = resolve_workspace(
        workspace,
        existing.as_ref(),
        ResolveOptions {
            offline: flags.offline,
            update: flags.update,
        },
        feature_options,
        selected,
        ui,
    )?;
    if resolution.lock_changed {
        if flags.locked {
            bail!(
                "the lock file `{}` needs to be updated but --locked was passed to prevent this",
                workspace.lock_path.display()
            );
        }
        if write_lock {
            write_lockfile(workspace, &resolution, ui)?;
        }
    }
    Ok(resolution)
}

fn validate_locked(workspace: &Workspace, existing: &Lockfile) -> Result<()> {
    let member_roots: BTreeMap<PathBuf, String> = workspace
        .members
        .iter()
        .map(|member| (member.root.clone(), member.manifest.package.name.clone()))
        .collect();
    for member in &workspace.members {
        let name = &member.manifest.package.name;
        let version = &member.manifest.package.version;
        if !existing.packages.iter().any(|package| {
            package.is_root() && package.name == *name && package.version == *version
        }) {
            bail!(
                "the lock file `{}` needs to be updated but --locked was passed to prevent this",
                workspace.lock_path.display()
            );
        }
        let requirements =
            collect_member_requirements(&member.manifest, &member.root, &member_roots)?;
        for requirement in &requirements.external {
            if crate::version::is_dynamic_requirement(&requirement.requirement) {
                continue;
            }
            let ga = requirement.ga();
            match existing.find(&ga) {
                Some(package) if package.version == requirement.version => {}
                _ => bail!(
                    "the lock file `{}` needs to be updated but --locked was passed to prevent this",
                    workspace.lock_path.display()
                ),
            }
        }
        for requirement in &requirements.internal {
            if workspace.member_by_name(&requirement.member).is_none() {
                bail!(
                    "path dependency `{}` of `{name}` is not a workspace member",
                    requirement.member
                );
            }
        }
    }
    Ok(())
}

fn write_lockfile(workspace: &Workspace, resolution: &Resolution, ui: Ui) -> Result<()> {
    let packages = resolution
        .lockfile
        .packages
        .iter()
        .filter(|package| !package.is_root())
        .count();
    if packages > 0 {
        ui.status(
            "Locking",
            &format!(
                "{packages} package{} to latest compatible versions",
                if packages == 1 { "" } else { "s" }
            ),
        );
    }
    resolution.lockfile.write(&workspace.lock_path)
}
