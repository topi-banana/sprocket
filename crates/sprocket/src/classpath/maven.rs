use anyhow::{Context, Result, anyhow};

use crate::pom::{Dependency, MavenScope};
use crate::repository::is_pom_packaging;
use crate::resolver::{Scope, propagate_scope};

use super::builder::ClasspathBuilder;
use super::entries::add_entry;
use super::entry::ClasspathEntry;
use super::state::{State, StateKind};

impl ClasspathBuilder<'_> {
    pub(super) fn visit_maven(&mut self, state: &State, ga: Option<&str>) -> Result<()> {
        let StateKind::Maven { group, artifact } = &state.kind else {
            return Ok(());
        };
        let ga = ga.unwrap_or_default();
        let locked = self.resolution.lockfile.find(ga).ok_or_else(|| {
            anyhow!(
                "resolved package `{ga}` is missing from the lock file; try running `sprocket update`"
            )
        })?;
        let effective = self.resolution.poms.get(ga).with_context(|| {
            format!("missing POM metadata for `{ga}` while computing classpath")
        })?;
        let artifact_kind_is_pom = state.artifact_kind.eq_ignore_ascii_case("pom");
        let packaging_is_pom = is_pom_packaging(&effective.packaging);
        let skip_artifact = artifact_kind_is_pom
            || (packaging_is_pom
                && state.artifact_kind.eq_ignore_ascii_case("jar")
                && state.classifier.is_none()
                && locked.checksum.is_none());
        if !skip_artifact {
            let entry = ClasspathEntry {
                group: group.clone(),
                artifact: artifact.clone(),
                version: locked.version.clone(),
                classifier: state.classifier.clone(),
                kind: state.artifact_kind.clone(),
                workspace_member: None,
            };
            add_entry(&mut self.classpaths, state.scope, entry);
        }
        if !state.expand {
            return Ok(());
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
            self.push_maven_dependency(state, ga, dependency, child_scope)?;
        }
        Ok(())
    }

    fn push_maven_dependency(
        &mut self,
        state: &State,
        ga: &str,
        dependency: &Dependency,
        child_scope: Scope,
    ) -> Result<()> {
        let original_child_ga = format!("{}:{}", dependency.group_id, dependency.artifact_id);
        let child_ga = self
            .resolution
            .relocations
            .get(&original_child_ga)
            .cloned()
            .unwrap_or_else(|| original_child_ga.clone());
        let (child_group, child_artifact) = child_ga
            .split_once(':')
            .ok_or_else(|| anyhow!("invalid relocated dependency key `{child_ga}`"))?;
        let child_version = self
            .resolution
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
        self.queue.push_back(State {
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
        Ok(())
    }
}
