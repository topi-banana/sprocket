use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use crate::manifest::{Exclusion, Manifest, NormalizedDependency};

use super::scope::{DependencySection, Scope};

#[derive(Debug, Clone)]
pub(crate) struct InternalRequirement {
    pub(crate) key: String,
    pub(crate) member: String,
    pub(crate) scope: Scope,
    pub(crate) transitive: bool,
    pub(crate) optional: bool,
    pub(crate) exclusions: Vec<Exclusion>,
    pub(crate) section: DependencySection,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct MemberRequirements {
    pub(crate) external: Vec<DirectRequirement>,
    pub(crate) internal: Vec<InternalRequirement>,
}

#[derive(Debug, Clone)]
pub(crate) struct DirectRequirement {
    pub(crate) section: DependencySection,
    pub(crate) key: String,
    pub(crate) optional: bool,
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) requirement: String,
    pub(crate) version: String,
    pub(crate) scope: Scope,
    pub(crate) exclusions: Vec<Exclusion>,
    pub(crate) transitive: bool,
    pub(super) force: bool,
    pub(crate) classifier: Option<String>,
    pub(crate) kind: String,
}

impl DirectRequirement {
    pub(crate) fn ga(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }
}

pub(crate) fn collect_member_requirements(
    manifest: &Manifest,
    project_root: &Path,
    member_roots: &BTreeMap<PathBuf, String>,
) -> Result<MemberRequirements> {
    let mut result = MemberRequirements::default();
    let sections: [(Vec<NormalizedDependency>, Scope, DependencySection, &str); 4] = [
        (
            manifest.main_dependencies()?,
            Scope::Compile,
            DependencySection::Normal,
            "dependencies",
        ),
        (
            manifest.dev_dependencies()?,
            Scope::Test,
            DependencySection::Dev,
            "dev-dependencies",
        ),
        (
            manifest.build_dependencies()?,
            Scope::Processor,
            DependencySection::Build,
            "build-dependencies",
        ),
        (
            manifest.annotation_processors()?,
            Scope::Processor,
            DependencySection::Build,
            "annotation-processors",
        ),
    ];
    for (dependencies, default_scope, section, section_name) in sections {
        for dependency in dependencies {
            let scope = Scope::from_manifest(dependency.scope.as_deref(), default_scope)?;
            if let Some(path) = &dependency.path {
                let member = resolve_path_member(path, project_root, member_roots, section_name)?;
                result.internal.push(InternalRequirement {
                    key: dependency.key,
                    member,
                    scope,
                    transitive: dependency.transitive,
                    optional: dependency.optional,
                    exclusions: dependency.exclusions,
                    section,
                });
                continue;
            }
            let Some(requirement) = dependency.version.clone() else {
                bail!(
                    "dependency `{}:{}` in [{section_name}] is missing a version",
                    dependency.group,
                    dependency.artifact
                );
            };
            result.external.push(DirectRequirement {
                section,
                key: dependency.key,
                optional: dependency.optional,
                group: dependency.group,
                artifact: dependency.artifact,
                requirement: requirement.clone(),
                version: requirement,
                scope,
                exclusions: dependency.exclusions,
                transitive: dependency.transitive,
                force: dependency.force,
                classifier: dependency.classifier,
                kind: dependency
                    .kind
                    .filter(|kind| !kind.trim().is_empty())
                    .unwrap_or_else(|| "jar".to_owned()),
            });
        }
    }
    Ok(result)
}

fn resolve_path_member(
    path: &str,
    project_root: &Path,
    member_roots: &BTreeMap<PathBuf, String>,
    section_name: &str,
) -> Result<String> {
    let candidate = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        project_root.join(path)
    };
    let canonical = candidate.canonicalize().with_context(|| {
        format!(
            "failed to resolve path dependency `{path}` declared in `{}`",
            project_root.display()
        )
    })?;
    let canonical_dir = if canonical.is_file() {
        canonical
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(canonical)
    } else {
        canonical
    };
    member_roots.get(&canonical_dir).cloned().ok_or_else(|| {
        anyhow!("path dependency `{path}` in [{section_name}] does not point to a workspace member")
    })
}
