use std::collections::BTreeMap;

use anyhow::Result;

use crate::features::FeatureOptions;
use crate::ui::Ui;
use crate::workspace::Workspace;

use super::flags::{BuildFlags, WorkspaceBuild};
use super::order::build_order;
use super::package::build_package_resolved;
use super::resolve::{ResolveFlags, resolve_workspace_project};

pub(crate) fn build_workspace_members(
    workspace: &Workspace,
    selected: &[usize],
    flags: BuildFlags,
    feature_options: &FeatureOptions,
    include_dev_dependencies: bool,
    ui: Ui,
) -> Result<WorkspaceBuild> {
    let resolution = resolve_workspace_project(
        workspace,
        ResolveFlags {
            offline: flags.offline,
            locked: flags.locked,
            update: false,
        },
        feature_options,
        selected,
        ui,
        true,
    )?;
    let order = build_order(workspace, &resolution, selected, include_dev_dependencies)?;
    let mut artifacts = BTreeMap::new();
    let mut results = BTreeMap::new();
    for index in order {
        let project = &workspace.members[index];
        let result =
            build_package_resolved(project, workspace, &resolution, &artifacts, flags, ui)?;
        let artifact_path = if flags.check_only {
            result.classes_dir.clone()
        } else {
            result.jar_path.clone()
        };
        artifacts.insert(project.manifest.package.name.clone(), artifact_path);
        results.insert(project.manifest.package.name.clone(), result);
    }
    Ok(WorkspaceBuild {
        resolution,
        results,
        artifacts,
    })
}
