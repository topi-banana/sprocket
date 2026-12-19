use std::collections::BTreeSet;

use crate::manifest::Exclusion;
use crate::resolver::Scope;

#[derive(Debug, Clone)]
pub(super) enum StateKind {
    Maven { group: String, artifact: String },
    Workspace { member: String },
}

#[derive(Debug, Clone)]
pub(super) struct State {
    pub(super) kind: StateKind,
    pub(super) version: String,
    pub(super) scope: Scope,
    pub(super) exclusions: BTreeSet<Exclusion>,
    pub(super) expand: bool,
    pub(super) classifier: Option<String>,
    pub(super) artifact_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct VisitedKey {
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

pub(super) fn visited_key(state: &State) -> (VisitedKey, Option<String>) {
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
