use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use anyhow::Result;

use crate::manifest::Exclusion;
use crate::pom::MavenScope;

use super::scope::{Scope, propagate_scope};
use super::{DirectRequirement, Resolver};

#[derive(Debug, Clone)]
struct TraversalState {
    group: String,
    artifact: String,
    version: String,
    scope: Scope,
    exclusions: BTreeSet<Exclusion>,
    expand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct VisitedState {
    group: String,
    artifact: String,
    version: String,
    scope: Scope,
    exclusions: Vec<Exclusion>,
    expand: bool,
}

pub(super) fn collect_constraints(
    resolver: &mut Resolver,
    direct: &[DirectRequirement],
    forced: &BTreeMap<String, String>,
    selected: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<String>>> {
    let mut constraints: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut visited: HashSet<VisitedState> = HashSet::new();
    let mut queue: VecDeque<TraversalState> = VecDeque::new();

    seed_direct(direct, selected, forced, &mut constraints, &mut queue);

    while let Some(state) = queue.pop_front() {
        let visited_state = VisitedState {
            group: state.group.clone(),
            artifact: state.artifact.clone(),
            version: state.version.clone(),
            scope: state.scope,
            exclusions: state.exclusions.iter().cloned().collect(),
            expand: state.expand,
        };
        if !visited.insert(visited_state) {
            continue;
        }
        let effective = resolver.load_effective(&state.group, &state.artifact, &state.version)?;
        if !state.expand {
            continue;
        }
        expand_dependencies(
            resolver,
            &state,
            &effective.dependencies,
            forced,
            selected,
            &mut constraints,
            &mut queue,
        )?;
    }
    Ok(constraints)
}

fn seed_direct(
    direct: &[DirectRequirement],
    selected: &BTreeMap<String, String>,
    forced: &BTreeMap<String, String>,
    constraints: &mut BTreeMap<String, Vec<String>>,
    queue: &mut VecDeque<TraversalState>,
) {
    for requirement in direct {
        let ga = requirement.ga();
        constraints
            .entry(ga.clone())
            .or_default()
            .push(requirement.version.clone());
        let version = selected
            .get(&ga)
            .or_else(|| forced.get(&ga))
            .cloned()
            .unwrap_or_else(|| requirement.version.clone());
        queue.push_back(TraversalState {
            group: requirement.group.clone(),
            artifact: requirement.artifact.clone(),
            version,
            scope: requirement.scope,
            exclusions: requirement.exclusions.iter().cloned().collect(),
            expand: requirement.transitive,
        });
    }
}

fn expand_dependencies(
    resolver: &mut Resolver,
    state: &TraversalState,
    dependencies: &[crate::pom::Dependency],
    forced: &BTreeMap<String, String>,
    selected: &BTreeMap<String, String>,
    constraints: &mut BTreeMap<String, Vec<String>>,
    queue: &mut VecDeque<TraversalState>,
) -> Result<()> {
    for dependency in dependencies {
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
        let child_version = resolver.resolve_requirement(
            &dependency.group_id,
            &dependency.artifact_id,
            &dependency.version,
            false,
        )?;
        let (child_group, child_artifact, child_version) = resolver.canonicalize(
            &dependency.group_id,
            &dependency.artifact_id,
            &child_version,
        )?;
        let child_ga = format!("{child_group}:{child_artifact}");
        constraints
            .entry(child_ga.clone())
            .or_default()
            .push(child_version.clone());
        let version = selected
            .get(&child_ga)
            .or_else(|| forced.get(&child_ga))
            .cloned()
            .unwrap_or_else(|| child_version.clone());
        let mut child_exclusions = state.exclusions.clone();
        for exclusion in &dependency.exclusions {
            child_exclusions.insert(exclusion.clone());
        }
        queue.push_back(TraversalState {
            group: child_group,
            artifact: child_artifact,
            version,
            scope: child_scope,
            exclusions: child_exclusions,
            expand: true,
        });
    }
    Ok(())
}
