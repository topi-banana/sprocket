use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};

use crate::features::{FeatureOptions, resolve_features};
use crate::lockfile::Lockfile;
use crate::repository::RepositoryClient;
use crate::ui::Ui;

use super::requirement::collect_member_requirements;
use super::{Resolution, ResolveOptions, Resolver};

impl Resolver {
    #[allow(clippy::too_many_lines)]
    fn finish_workspace_resolution(
        &mut self,
        members: &BTreeMap<String, (String, super::MemberRequirements)>,
        existing_lock: Option<&Lockfile>,
    ) -> Result<Resolution> {
        let mut all_external = Vec::new();
        let mut ranges = Vec::with_capacity(members.len());
        for (name, (_, requirements)) in members {
            let start = all_external.len();
            all_external.extend(requirements.external.clone());
            let end = all_external.len();
            ranges.push((name.clone(), start, end));
        }
        let (selected, poms) = self.resolve_fixed_point(&mut all_external)?;
        let lockfile =
            self.build_workspace_lockfile(members, &ranges, &all_external, &selected, &poms)?;
        self.prefetch_junit_launcher(&selected);
        let lock_changed = existing_lock != Some(&lockfile);

        let mut member_map = BTreeMap::new();
        for (name, start, end) in &ranges {
            let (_, requirements) = members
                .get(name)
                .ok_or_else(|| anyhow!("missing member requirements for `{name}`"))?;
            let mut requirements = requirements.clone();
            requirements.external = all_external[*start..*end].to_vec();
            member_map.insert(name.clone(), requirements);
        }

        Ok(Resolution {
            lockfile,
            lock_changed,
            poms,
            relocations: self.relocations.clone(),
            members: member_map,
            features: BTreeMap::new(),
        })
    }
}

pub(crate) fn resolve_workspace(
    workspace: &crate::workspace::Workspace,
    existing_lock: Option<&Lockfile>,
    options: ResolveOptions,
    feature_options: &FeatureOptions,
    selected: &[usize],
    ui: Ui,
) -> Result<Resolution> {
    let active_features = resolve_features(workspace, selected, feature_options)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), options.offline, ui);
    let mut resolver = Resolver::new(client, existing_lock, options.update);
    let member_roots: BTreeMap<PathBuf, String> = workspace
        .members
        .iter()
        .map(|member| (member.root.clone(), member.manifest.package.name.clone()))
        .collect();
    let mut member_inputs = BTreeMap::new();
    for member in &workspace.members {
        let requirements =
            collect_member_requirements(&member.manifest, &member.root, &member_roots)
                .with_context(|| {
                    format!(
                        "failed to collect dependencies for workspace member `{}`",
                        member.manifest.package.name
                    )
                })?;
        member_inputs.insert(
            member.manifest.package.name.clone(),
            (member.manifest.package.version.clone(), requirements),
        );
    }
    let spinner = ui.spinner("Resolving dependencies");
    let result = resolver.finish_workspace_resolution(&member_inputs, existing_lock);
    spinner.finish_and_clear();
    let mut resolution = result?;
    resolution.features = active_features;
    if ui.verbose > 0 {
        ui.verbose(&format!(
            "resolved {} packages",
            resolution
                .lockfile
                .packages
                .iter()
                .filter(|p| !p.is_root())
                .count()
        ));
    }
    Ok(resolution)
}
