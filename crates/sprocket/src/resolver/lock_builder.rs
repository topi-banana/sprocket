use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow};

use crate::lockfile::{LOCKFILE_VERSION, LockedPackage, Lockfile};
use crate::pom::{EffectivePom, MavenScope};
use crate::repository::{is_pom_packaging, packaging_artifact, sha256_file};

use super::Resolver;
use super::requirement::{DirectRequirement, MemberRequirements};

impl Resolver {
    #[allow(clippy::too_many_lines)]
    pub(super) fn build_workspace_lockfile(
        &self,
        members: &BTreeMap<String, (String, MemberRequirements)>,
        ranges: &[(String, usize, usize)],
        all_external: &[DirectRequirement],
        selected: &BTreeMap<String, String>,
        poms: &BTreeMap<String, EffectivePom>,
    ) -> Result<Lockfile> {
        let mut packages = Vec::with_capacity(selected.len() + members.len());
        for (name, (version, requirements)) in members {
            let mut dependencies: Vec<String> = requirements
                .internal
                .iter()
                .map(|requirement| requirement.member.clone())
                .collect();
            if let Some((_, start, end)) = ranges
                .iter()
                .find(|(member_name, _, _)| member_name == name)
            {
                dependencies.extend(all_external[*start..*end].iter().map(DirectRequirement::ga));
            }
            dependencies.sort();
            dependencies.dedup();
            packages.push(LockedPackage {
                name: name.clone(),
                version: version.clone(),
                source: None,
                checksum: None,
                dependencies,
            });
        }

        for (ga, version) in selected {
            let (group, artifact) = ga
                .split_once(':')
                .ok_or_else(|| anyhow!("invalid dependency key `{ga}`"))?;
            let effective = poms
                .get(ga)
                .ok_or_else(|| anyhow!("missing effective POM for `{ga}`"))?;
            let source;
            let mut checksum = None;
            let artifact_file =
                if let Some((extension, classifier)) = packaging_artifact(&effective.packaging) {
                    Some(
                        self.client
                            .ensure_artifact(
                                group,
                                artifact,
                                version,
                                classifier.as_deref(),
                                &extension,
                                true,
                            )
                            .with_context(|| {
                                format!("failed to download artifact {group}:{artifact}:{version}")
                            })?,
                    )
                } else if is_pom_packaging(&effective.packaging) {
                    // Some repositories publish a jar alongside a pom-packaged POM
                    // (for example Fabric's fabric-loader). Use it when present.
                    self.client
                        .find_artifact(group, artifact, version, None, "jar", true)?
                } else {
                    None
                };
            if let Some(file) = artifact_file {
                checksum =
                    Some(sha256_file(&file.path).with_context(|| {
                        format!("failed to checksum `{}`", file.path.display())
                    })?);
                source = Some(format!("registry+{}", file.repository));
            } else {
                source = self
                    .client
                    .source_for_cached(group, artifact, version, None, "pom")
                    .map(|repository| format!("registry+{repository}"));
            }

            let mut dependencies: Vec<String> = effective
                .dependencies
                .iter()
                .filter(|dependency| !dependency.optional)
                .filter(|dependency| {
                    matches!(dependency.scope, MavenScope::Compile | MavenScope::Runtime)
                })
                .map(|dependency| {
                    let ga = format!("{}:{}", dependency.group_id, dependency.artifact_id);
                    self.relocations.get(&ga).cloned().unwrap_or(ga)
                })
                .filter(|dependency| selected.contains_key(dependency))
                .collect();
            dependencies.sort();
            dependencies.dedup();

            packages.push(LockedPackage {
                name: ga.clone(),
                version: version.clone(),
                source,
                checksum,
                dependencies,
            });
        }

        Ok(Lockfile {
            version: LOCKFILE_VERSION,
            packages,
        })
    }
}
