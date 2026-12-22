use anyhow::{Result, anyhow};

use crate::resolver::{DependencySection, MemberRequirements, propagate_scope};

use super::builder::ClasspathBuilder;
use super::entries::{add_entry, transitive_maven_scope};
use super::entry::ClasspathEntry;
use super::state::{State, StateKind};

impl ClasspathBuilder<'_> {
    pub(super) fn visit_workspace(&mut self, state: &State, target: &str) -> Result<()> {
        let target_project = self
            .workspace
            .member_by_name(target)
            .ok_or_else(|| anyhow!("workspace dependency `{target}` is not a workspace member"))?;
        let entry = ClasspathEntry {
            group: String::new(),
            artifact: target.to_owned(),
            version: target_project.manifest.package.version.clone(),
            classifier: None,
            kind: "workspace".to_owned(),
            workspace_member: Some(target.to_owned()),
        };
        add_entry(&mut self.classpaths, state.scope, entry);
        if !state.expand {
            return Ok(());
        }
        let target_requirements = self.resolution.members.get(target).ok_or_else(|| {
            anyhow!("workspace member `{target}` is missing from dependency resolution")
        })?;
        self.push_external_dependencies(state, target, target_requirements);
        self.push_internal_dependencies(state, target, target_requirements);
        Ok(())
    }

    fn push_external_dependencies(
        &mut self,
        state: &State,
        target: &str,
        target_requirements: &MemberRequirements,
    ) {
        let requirements = target_requirements
            .external
            .iter()
            .filter(|requirement| requirement.section == DependencySection::Normal)
            .filter(|requirement| {
                self.resolution
                    .dependency_enabled(target, &requirement.key, requirement.optional)
            });
        for requirement in requirements {
            let Some(child_maven_scope) = transitive_maven_scope(requirement.scope) else {
                continue;
            };
            if state
                .exclusions
                .iter()
                .any(|exclusion| exclusion.matches(&requirement.group, &requirement.artifact))
            {
                continue;
            }
            let Some(child_scope) = propagate_scope(state.scope, child_maven_scope) else {
                continue;
            };
            let ga = requirement.ga();
            let child_version = self.resolution.lockfile.find(&ga).map_or_else(
                || requirement.version.clone(),
                |package| package.version.clone(),
            );
            let mut child_exclusions = state.exclusions.clone();
            for exclusion in &requirement.exclusions {
                child_exclusions.insert(exclusion.clone());
            }
            self.queue.push_back(State {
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
    }

    fn push_internal_dependencies(
        &mut self,
        state: &State,
        target: &str,
        target_requirements: &MemberRequirements,
    ) {
        let requirements = target_requirements
            .internal
            .iter()
            .filter(|requirement| requirement.section == DependencySection::Normal)
            .filter(|requirement| {
                self.resolution
                    .dependency_enabled(target, &requirement.key, requirement.optional)
            });
        for requirement in requirements {
            let Some(child_maven_scope) = transitive_maven_scope(requirement.scope) else {
                continue;
            };
            let Some(child_scope) = propagate_scope(state.scope, child_maven_scope) else {
                continue;
            };
            let mut child_exclusions = state.exclusions.clone();
            for exclusion in &requirement.exclusions {
                child_exclusions.insert(exclusion.clone());
            }
            let target_version = self
                .workspace
                .member_by_name(&requirement.member)
                .map(|project| project.manifest.package.version.clone())
                .unwrap_or_default();
            self.queue.push_back(State {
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
