use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, anyhow};

use crate::lockfile::Lockfile;
use crate::version::{compare_versions, is_dynamic_requirement, select_version, version_matches};

use super::{DependencyDeclaration, OutdatedDependency, OutdatedReport};

pub(super) fn analyze_declarations(
    workspace_root: &Path,
    declarations: &[DependencyDeclaration],
    lockfile: Option<&Lockfile>,
    versions: &BTreeMap<String, Vec<String>>,
) -> Result<OutdatedReport> {
    let mut dependencies = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let available = versions.get(&declaration.ga).ok_or_else(|| {
            anyhow!(
                "missing version metadata for dependency `{}`",
                declaration.ga
            )
        })?;
        let latest_compatible = select_version(&declaration.requirement, available);
        let latest = select_version("latest.release", available)
            .or_else(|| select_version("latest.integration", available))
            .ok_or_else(|| {
                anyhow!(
                    "maven-metadata.xml for `{}` contains no selectable versions",
                    declaration.ga
                )
            })?;
        let dynamic = is_dynamic_requirement(&declaration.requirement);
        let current = if dynamic {
            match lockfile.and_then(|lock| lock.find(&declaration.ga)) {
                Some(locked) if version_matches(&declaration.requirement, &locked.version) => {
                    locked.version.clone()
                }
                _ => latest_compatible
                    .clone()
                    .unwrap_or_else(|| declaration.requirement.clone()),
            }
        } else {
            declaration.requirement.clone()
        };
        let update_available = compare_versions(&latest, &current) == Ordering::Greater;
        let compatible_update_available = latest_compatible
            .as_deref()
            .is_some_and(|compatible| compare_versions(compatible, &current) == Ordering::Greater);
        let manifest = declaration
            .manifest
            .strip_prefix(workspace_root)
            .unwrap_or(&declaration.manifest)
            .to_string_lossy()
            .replace('\\', "/");
        dependencies.push(OutdatedDependency {
            name: declaration.ga.clone(),
            member: declaration.member.clone(),
            manifest,
            section: declaration.section,
            requirement: declaration.requirement.clone(),
            current,
            latest,
            latest_compatible,
            update_available,
            compatible_update_available,
        });
    }
    let outdated = dependencies
        .iter()
        .filter(|dependency| dependency.update_available)
        .count();
    Ok(OutdatedReport {
        version: 1,
        outdated,
        dependencies,
    })
}
