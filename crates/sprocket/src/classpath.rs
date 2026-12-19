use std::collections::{BTreeSet, HashSet, VecDeque};

use anyhow::{Context, Result, anyhow};
use serde::Serialize;

use crate::build::Project;
use crate::manifest::Exclusion;
use crate::pom::MavenScope;
use crate::resolver::{DependencySection, Resolution, Scope, propagate_scope};
use crate::workspace::Workspace;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub(crate) struct ClasspathEntry {
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) classifier: Option<String>,
    pub(crate) kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) workspace_member: Option<String>,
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
enum StateKind {
    Maven { group: String, artifact: String },
    Workspace { member: String },
}

#[derive(Debug, Clone)]
struct State {
    kind: StateKind,
    version: String,
    scope: Scope,
    exclusions: BTreeSet<Exclusion>,
    expand: bool,
    classifier: Option<String>,
    artifact_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct VisitedKey {
    group: Option<String>,
    artifact: Option<String>,
    workspace_member: Option<String>,
    version: String,
    scope: Scope,
    exclusions: Vec<Exclusion>,
    expand: bool,
    classifier: Option<String>,
    kind: String,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn compute_classpaths(
    member: &Project,
    workspace: &Workspace,
    resolution: &Resolution,
) -> Result<Classpaths> {
    let mut classpaths = Classpaths::default();
    let mut queue: VecDeque<State> = VecDeque::new();
    let mut visited: HashSet<VisitedKey> = HashSet::new();

    let member_name = &member.manifest.package.name;
    let requirements = resolution.members.get(member_name).ok_or_else(|| {
        anyhow!("workspace member `{member_name}` is missing from dependency resolution")
    })?;

    for requirement in &requirements.external {
        let ga = requirement.ga();
        let version = resolution.lockfile.find(&ga).map_or_else(
            || requirement.version.clone(),
            |package| package.version.clone(),
        );
        queue.push_back(State {
            kind: StateKind::Maven {
                group: requirement.group.clone(),
                artifact: requirement.artifact.clone(),
            },
            version,
            scope: requirement.scope,
            exclusions: requirement.exclusions.iter().cloned().collect(),
            expand: requirement.transitive,
            classifier: requirement.classifier.clone(),
            artifact_kind: requirement.kind.clone(),
        });
    }
    for requirement in &requirements.internal {
        let version = workspace
            .member_by_name(&requirement.member)
            .map(|target| target.manifest.package.version.clone())
            .unwrap_or_default();
        queue.push_back(State {
            kind: StateKind::Workspace {
                member: requirement.member.clone(),
            },
            version,
            scope: requirement.scope,
            exclusions: requirement.exclusions.iter().cloned().collect(),
            expand: requirement.transitive,
            classifier: None,
            artifact_kind: "workspace".to_owned(),
        });
    }

    while let Some(state) = queue.pop_front() {
        let (key, ga) = visited_key(&state);
        if !visited.insert(key) {
            continue;
        }
        let scope = state.scope;
        match &state.kind {
            StateKind::Maven { group, artifact } => {
                let ga = ga.as_deref().unwrap_or_default();
                let locked = resolution.lockfile.find(ga).ok_or_else(|| {
                    anyhow!(
                        "resolved package `{ga}` is missing from the lock file; try running `sprocket update`"
                    )
                })?;
                let effective = resolution.poms.get(ga).with_context(|| {
                    format!("missing POM metadata for `{ga}` while computing classpath")
                })?;
                let artifact_kind_is_pom = state.artifact_kind.eq_ignore_ascii_case("pom");
                let packaging_is_pom = effective.packaging.trim().eq_ignore_ascii_case("pom");
                let skip_artifact = artifact_kind_is_pom
                    || (packaging_is_pom
                        && state.artifact_kind.eq_ignore_ascii_case("jar")
                        && state.classifier.is_none());
                if !skip_artifact {
                    let entry = ClasspathEntry {
                        group: group.clone(),
                        artifact: artifact.clone(),
                        version: locked.version.clone(),
                        classifier: state.classifier.clone(),
                        kind: state.artifact_kind.clone(),
                        workspace_member: None,
                    };
                    add_entry(&mut classpaths, scope, entry);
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
                    if state.exclusions.iter().any(|exclusion| {
                        exclusion.matches(&dependency.group_id, &dependency.artifact_id)
                    }) {
                        continue;
                    }
                    let Some(child_scope) = propagate_scope(scope, dependency.scope) else {
                        continue;
                    };
                    let original_child_ga =
                        format!("{}:{}", dependency.group_id, dependency.artifact_id);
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
                        kind: StateKind::Maven {
                            group: child_group.to_owned(),
                            artifact: child_artifact.to_owned(),
                        },
                        version: child_version,
                        scope: child_scope,
                        exclusions: child_exclusions,
                        expand: true,
                        classifier: dependency.classifier.clone(),
                        artifact_kind: dependency.kind.clone(),
                    });
                }
            }
            StateKind::Workspace { member: target } => {
                let target_project = workspace.member_by_name(target).ok_or_else(|| {
                    anyhow!("workspace dependency `{target}` is not a workspace member")
                })?;
                let entry = ClasspathEntry {
                    group: String::new(),
                    artifact: target.clone(),
                    version: target_project.manifest.package.version.clone(),
                    classifier: None,
                    kind: "workspace".to_owned(),
                    workspace_member: Some(target.clone()),
                };
                add_entry(&mut classpaths, scope, entry);
                if !state.expand {
                    continue;
                }
                let target_requirements = resolution.members.get(target).ok_or_else(|| {
                    anyhow!("workspace member `{target}` is missing from dependency resolution")
                })?;
                for requirement in target_requirements
                    .external
                    .iter()
                    .filter(|requirement| requirement.section == DependencySection::Normal)
                {
                    let Some(child_maven_scope) = transitive_maven_scope(requirement.scope) else {
                        continue;
                    };
                    if state.exclusions.iter().any(|exclusion| {
                        exclusion.matches(&requirement.group, &requirement.artifact)
                    }) {
                        continue;
                    }
                    let Some(child_scope) = propagate_scope(scope, child_maven_scope) else {
                        continue;
                    };
                    let ga = requirement.ga();
                    let child_version = resolution.lockfile.find(&ga).map_or_else(
                        || requirement.version.clone(),
                        |package| package.version.clone(),
                    );
                    let mut child_exclusions = state.exclusions.clone();
                    for exclusion in &requirement.exclusions {
                        child_exclusions.insert(exclusion.clone());
                    }
                    queue.push_back(State {
                        kind: StateKind::Maven {
                            group: requirement.group.clone(),
                            artifact: requirement.artifact.clone(),
                        },
                        version: child_version,
                        scope: child_scope,
                        exclusions: child_exclusions,
                        expand: requirement.transitive,
                        classifier: requirement.classifier.clone(),
                        artifact_kind: requirement.kind.clone(),
                    });
                }
                for requirement in target_requirements
                    .internal
                    .iter()
                    .filter(|requirement| requirement.section == DependencySection::Normal)
                {
                    let Some(child_maven_scope) = transitive_maven_scope(requirement.scope) else {
                        continue;
                    };
                    let Some(child_scope) = propagate_scope(scope, child_maven_scope) else {
                        continue;
                    };
                    let mut child_exclusions = state.exclusions.clone();
                    for exclusion in &requirement.exclusions {
                        child_exclusions.insert(exclusion.clone());
                    }
                    let target_version = workspace
                        .member_by_name(&requirement.member)
                        .map(|project| project.manifest.package.version.clone())
                        .unwrap_or_default();
                    queue.push_back(State {
                        kind: StateKind::Workspace {
                            member: requirement.member.clone(),
                        },
                        version: target_version,
                        scope: child_scope,
                        exclusions: child_exclusions,
                        expand: requirement.transitive,
                        classifier: None,
                        artifact_kind: "workspace".to_owned(),
                    });
                }
            }
        }
    }

    Ok(classpaths)
}

const fn transitive_maven_scope(scope: Scope) -> Option<MavenScope> {
    match scope {
        Scope::Compile => Some(MavenScope::Compile),
        Scope::Runtime => Some(MavenScope::Runtime),
        Scope::Test | Scope::Provided | Scope::Processor => None,
    }
}

fn visited_key(state: &State) -> (VisitedKey, Option<String>) {
    let (group, artifact, workspace_member, ga) = match &state.kind {
        StateKind::Maven { group, artifact } => (
            Some(group.clone()),
            Some(artifact.clone()),
            None,
            Some(format!("{group}:{artifact}")),
        ),
        StateKind::Workspace { member } => (None, None, Some(member.clone()), None),
    };
    (
        VisitedKey {
            group,
            artifact,
            workspace_member,
            version: state.version.clone(),
            scope: state.scope,
            exclusions: state.exclusions.iter().cloned().collect(),
            expand: state.expand,
            classifier: state.classifier.clone(),
            kind: state.artifact_kind.clone(),
        },
        ga,
    )
}

fn add_entry(classpaths: &mut Classpaths, scope: Scope, entry: ClasspathEntry) {
    match scope {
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

fn push_unique(entries: &mut Vec<ClasspathEntry>, entry: ClasspathEntry) {
    if !entries.iter().any(|existing| {
        existing.group == entry.group
            && existing.artifact == entry.artifact
            && existing.classifier == entry.classifier
            && existing.kind == entry.kind
            && existing.workspace_member == entry.workspace_member
    }) {
        entries.push(entry);
    }
}
