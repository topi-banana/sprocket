use std::collections::{BTreeSet, HashSet, VecDeque};

use anyhow::{Context, Result, anyhow};
use serde::Serialize;

use crate::manifest::{Exclusion, Manifest};
use crate::pom::MavenScope;
use crate::resolver::{DirectRequirement, Resolution, Scope, propagate_scope};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub(crate) struct ClasspathEntry {
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) classifier: Option<String>,
    pub(crate) kind: String,
}

impl ClasspathEntry {
    pub(crate) fn ga(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Classpaths {
    pub(crate) compile: Vec<ClasspathEntry>,
    pub(crate) runtime: Vec<ClasspathEntry>,
    pub(crate) test: Vec<ClasspathEntry>,
    pub(crate) processor: Vec<ClasspathEntry>,
}

#[derive(Debug, Clone)]
struct State {
    group: String,
    artifact: String,
    version: String,
    scope: Scope,
    exclusions: BTreeSet<Exclusion>,
    expand: bool,
    classifier: Option<String>,
    kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct VisitedKey {
    group: String,
    artifact: String,
    version: String,
    scope: Scope,
    exclusions: Vec<Exclusion>,
    expand: bool,
    classifier: Option<String>,
    kind: String,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn compute_classpaths(
    manifest: &Manifest,
    resolution: &Resolution,
) -> Result<Classpaths> {
    let mut classpaths = Classpaths::default();
    let mut queue: VecDeque<State> = VecDeque::new();
    let mut visited: HashSet<VisitedKey> = HashSet::new();

    for requirement in &resolution.direct {
        let ga = requirement.ga();
        let version = resolution.lockfile.find(&ga).map_or_else(
            || requirement.version.clone(),
            |package| package.version.clone(),
        );
        queue.push_back(direct_state(requirement, version));
    }

    while let Some(state) = queue.pop_front() {
        let key = VisitedKey {
            group: state.group.clone(),
            artifact: state.artifact.clone(),
            version: state.version.clone(),
            scope: state.scope,
            exclusions: state.exclusions.iter().cloned().collect(),
            expand: state.expand,
            classifier: state.classifier.clone(),
            kind: state.kind.clone(),
        };
        if !visited.insert(key) {
            continue;
        }
        let ga = format!("{}:{}", state.group, state.artifact);
        let locked = resolution.lockfile.find(&ga).ok_or_else(|| {
            anyhow!(
                "resolved package `{ga}` is missing from the lock file; try running `sprocket update`"
            )
        })?;
        let effective = resolution.poms.get(&ga).with_context(|| {
            format!("missing POM metadata for `{ga}` while computing classpath")
        })?;

        let artifact_kind_is_pom = state.kind.eq_ignore_ascii_case("pom");
        let packaging_is_pom = effective.packaging.trim().eq_ignore_ascii_case("pom");
        let skip_artifact = artifact_kind_is_pom
            || (packaging_is_pom
                && state.kind.eq_ignore_ascii_case("jar")
                && state.classifier.is_none());
        if !skip_artifact {
            let entry = ClasspathEntry {
                group: state.group.clone(),
                artifact: state.artifact.clone(),
                version: locked.version.clone(),
                classifier: state.classifier.clone(),
                kind: state.kind.clone(),
            };
            match state.scope {
                Scope::Compile => {
                    push_unique(&mut classpaths.compile, entry.clone());
                    push_unique(&mut classpaths.runtime, entry.clone());
                    push_unique(&mut classpaths.test, entry);
                }
                Scope::Runtime => {
                    push_unique(&mut classpaths.runtime, entry.clone());
                    push_unique(&mut classpaths.test, entry);
                }
                Scope::Test => push_unique(&mut classpaths.test, entry),
                Scope::Provided => {
                    push_unique(&mut classpaths.compile, entry.clone());
                    push_unique(&mut classpaths.test, entry);
                }
                Scope::Processor => push_unique(&mut classpaths.processor, entry),
            }
        }

        if !state.expand {
            continue;
        }
        for dependency in &effective.dependencies {
            if dependency.optional {
                continue;
            }
            if !matches!(dependency.scope, MavenScope::Compile | MavenScope::Runtime) {
                continue;
            }
            if state
                .exclusions
                .iter()
                .any(|exclusion| exclusion.matches(&dependency.group_id, &dependency.artifact_id))
            {
                continue;
            }
            let Some(child_scope) = propagate_scope(state.scope, dependency.scope) else {
                continue;
            };
            let original_child_ga = format!("{}:{}", dependency.group_id, dependency.artifact_id);
            let child_ga = resolution
                .relocations
                .get(&original_child_ga)
                .cloned()
                .unwrap_or_else(|| original_child_ga.clone());
            let (child_group, child_artifact) = child_ga
                .split_once(':')
                .ok_or_else(|| anyhow!("invalid relocated dependency key `{child_ga}`"))?;
            let child_version = resolution
                .lockfile
                .find(&child_ga)
                .map(|package| package.version.clone())
                .ok_or_else(|| {
                    anyhow!(
                        "transitive dependency `{child_ga}` of `{ga}` is missing from the lock file"
                    )
                })?;
            let mut child_exclusions = state.exclusions.clone();
            for exclusion in &dependency.exclusions {
                child_exclusions.insert(exclusion.clone());
            }
            queue.push_back(State {
                group: child_group.to_owned(),
                artifact: child_artifact.to_owned(),
                version: child_version,
                scope: child_scope,
                exclusions: child_exclusions,
                expand: true,
                classifier: dependency.classifier.clone(),
                kind: dependency.kind.clone(),
            });
        }
    }

    let _ = manifest;
    Ok(classpaths)
}

fn direct_state(requirement: &DirectRequirement, version: String) -> State {
    State {
        group: requirement.group.clone(),
        artifact: requirement.artifact.clone(),
        version,
        scope: requirement.scope,
        exclusions: requirement.exclusions.iter().cloned().collect(),
        expand: requirement.transitive,
        classifier: requirement.classifier.clone(),
        kind: requirement.kind.clone(),
    }
}

fn push_unique(entries: &mut Vec<ClasspathEntry>, entry: ClasspathEntry) {
    if !entries.iter().any(|existing| {
        existing.group == entry.group
            && existing.artifact == entry.artifact
            && existing.classifier == entry.classifier
            && existing.kind == entry.kind
    }) {
        entries.push(entry);
    }
}
