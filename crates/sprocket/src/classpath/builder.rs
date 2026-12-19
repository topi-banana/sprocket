use std::collections::{HashSet, VecDeque};

use crate::resolver::Resolution;
use crate::workspace::Workspace;

use super::entry::Classpaths;
use super::state::{State, VisitedKey};

pub(super) struct ClasspathBuilder<'a> {
    pub(super) workspace: &'a Workspace,
    pub(super) resolution: &'a Resolution,
    pub(super) classpaths: Classpaths,
    pub(super) queue: VecDeque<State>,
    pub(super) visited: HashSet<VisitedKey>,
}

impl<'a> ClasspathBuilder<'a> {
    pub(super) fn new(workspace: &'a Workspace, resolution: &'a Resolution) -> Self {
        Self {
            workspace,
            resolution,
            classpaths: Classpaths::default(),
            queue: VecDeque::new(),
            visited: HashSet::new(),
        }
    }
}
