use anyhow::{Result, anyhow};

use crate::build::Project;
use crate::resolver::Resolution;
use crate::workspace::Workspace;

use super::builder::ClasspathBuilder;
use super::entry::Classpaths;
use super::state::{State, StateKind, visited_key};

pub(crate) fn compute_classpaths(
    member: &Project,
    workspace: &Workspace,
    resolution: &Resolution,
) -> Result<Classpaths> {
    let mut builder = ClasspathBuilder::new(workspace, resolution);
    builder.seed(member)?;
    while let Some(state) = builder.queue.pop_front() {
        let (key, ga) = visited_key(&state);
        if !builder.visited.insert(key) {
            continue;
        }
        match &state.kind {
            StateKind::Maven { .. } => builder.visit_maven(&state, ga.as_deref())?,
            StateKind::Workspace { member } => builder.visit_workspace(&state, member)?,
        }
    }
    Ok(builder.classpaths)
}

impl ClasspathBuilder<'_> {
    fn seed(&mut self, member: &Project) -> Result<()> {
        let member_name = &member.manifest.package.name;
        let requirements = self.resolution.members.get(member_name).ok_or_else(|| {
            anyhow!("workspace member `{member_name}` is missing from dependency resolution")
        })?;

        for requirement in &requirements.external {
            if !self.resolution.dependency_enabled(
                member_name,
                &requirement.key,
                requirement.optional,
            ) {
                continue;
            }
            let ga = requirement.ga();
            let version = self.resolution.lockfile.find(&ga).map_or_else(
                || requirement.version.clone(),
                |package| package.version.clone(),
            );
            self.queue.push_back(State {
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
            if !self.resolution.dependency_enabled(
                member_name,
                &requirement.key,
                requirement.optional,
            ) {
                continue;
            }
            let version = self
                .workspace
                .member_by_name(&requirement.member)
                .map(|target| target.manifest.package.version.clone())
                .unwrap_or_default();
            self.queue.push_back(State {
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
        Ok(())
    }
}
