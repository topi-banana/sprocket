use std::collections::BTreeMap;

use anyhow::{Context as _, Result};

use crate::lockfile::Lockfile;
use crate::manifest::NormalizedDependency;
use crate::repository::RepositoryClient;
use crate::workspace::Workspace;

use super::DependencyDeclaration;
use super::analyze::analyze_declarations;

pub(super) fn check_outdated(
    workspace: &Workspace,
    selected: &[usize],
    client: &RepositoryClient,
    lockfile: Option<&Lockfile>,
) -> Result<super::OutdatedReport> {
    let declarations = collect_dependencies(workspace, selected)?;
    let mut versions = BTreeMap::new();
    for declaration in &declarations {
        if versions.contains_key(&declaration.ga) {
            continue;
        }
        let available = client
            .fetch_metadata_versions(&declaration.group, &declaration.artifact)
            .with_context(|| {
                format!(
                    "failed to fetch available versions for `{}`",
                    declaration.ga
                )
            })?;
        versions.insert(declaration.ga.clone(), available);
    }
    analyze_declarations(&workspace.root, &declarations, lockfile, &versions)
}

pub(super) fn collect_dependencies(
    workspace: &Workspace,
    selected: &[usize],
) -> Result<Vec<DependencyDeclaration>> {
    let mut declarations = Vec::new();
    for &index in selected {
        let member = &workspace.members[index];
        let sections: [(&'static str, Vec<NormalizedDependency>); 4] = [
            ("dependencies", member.manifest.main_dependencies()?),
            ("dev-dependencies", member.manifest.dev_dependencies()?),
            ("build-dependencies", member.manifest.build_dependencies()?),
            (
                "annotation-processors",
                member.manifest.annotation_processors()?,
            ),
        ];
        for (section, dependencies) in sections {
            for dependency in dependencies {
                if dependency.path.is_some() {
                    continue;
                }
                let Some(requirement) = dependency.version else {
                    continue;
                };
                let ga = format!("{}:{}", dependency.group, dependency.artifact);
                declarations.push(DependencyDeclaration {
                    member: member.manifest.package.name.clone(),
                    manifest: member.manifest_path.clone(),
                    section,
                    group: dependency.group,
                    artifact: dependency.artifact,
                    requirement,
                    ga,
                });
            }
        }
    }
    Ok(declarations)
}
