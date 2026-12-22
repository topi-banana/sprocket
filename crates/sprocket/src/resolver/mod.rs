mod finish;
mod fixed_point;
mod junit;
mod lock_builder;
mod pom_loader;
mod relocation;
mod requirement;
mod scope;
mod traversal;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use anyhow::Result;

use crate::features::MemberFeatures;
use crate::lockfile::Lockfile;
use crate::pom::EffectivePom;
use crate::repository::RepositoryClient;
use crate::version::{is_dynamic_requirement, version_matches};

pub(crate) use finish::resolve_workspace;
pub(crate) use requirement::{DirectRequirement, MemberRequirements, collect_member_requirements};
pub(crate) use scope::{DependencySection, Scope, propagate_scope};

#[derive(Debug, Clone, Copy)]
pub(crate) struct ResolveOptions {
    pub(crate) offline: bool,
    pub(crate) update: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Resolution {
    pub(crate) lockfile: Lockfile,
    pub(crate) lock_changed: bool,
    pub(crate) poms: BTreeMap<String, EffectivePom>,
    pub(crate) relocations: BTreeMap<String, String>,
    pub(crate) members: BTreeMap<String, MemberRequirements>,
    pub(crate) features: BTreeMap<String, MemberFeatures>,
}

impl Resolution {
    pub(crate) fn enabled_features(&self, member: &str) -> Vec<String> {
        self.features
            .get(member)
            .map(MemberFeatures::names)
            .unwrap_or_default()
    }

    pub(crate) fn dependency_enabled(&self, member: &str, key: &str, optional: bool) -> bool {
        self.features
            .get(member)
            .is_none_or(|features| features.dependency_enabled(key, optional))
    }
}

struct Resolver {
    client: RepositoryClient,
    effective_cache: HashMap<(String, String, String), Rc<EffectivePom>>,
    load_stack: Vec<(String, String, String)>,
    requirement_cache: HashMap<(String, String, String), String>,
    relocations: BTreeMap<String, String>,
    lock_preferred: BTreeMap<String, String>,
    allow_lock_preferred: bool,
}

impl Resolver {
    fn new(client: RepositoryClient, existing_lock: Option<&Lockfile>, update: bool) -> Self {
        let mut lock_preferred = BTreeMap::new();
        if let Some(lock) = existing_lock {
            for package in &lock.packages {
                if !package.is_root() {
                    lock_preferred.insert(package.name.clone(), package.version.clone());
                }
            }
        }
        Self {
            client,
            effective_cache: HashMap::new(),
            load_stack: Vec::new(),
            requirement_cache: HashMap::new(),
            relocations: BTreeMap::new(),
            lock_preferred,
            allow_lock_preferred: !update,
        }
    }

    fn resolve_requirement(
        &mut self,
        group: &str,
        artifact: &str,
        requirement: &str,
        is_direct: bool,
    ) -> Result<String> {
        let requirement = requirement.trim();
        if !is_dynamic_requirement(requirement) {
            return Ok(requirement.to_owned());
        }
        let ga = format!("{group}:{artifact}");
        if let Some(version) = self.lock_preferred.get(&ga) {
            if self.allow_lock_preferred && version_matches(requirement, version) {
                return Ok(version.clone());
            }
        }
        if is_direct && self.allow_lock_preferred {
            if let Some(version) = self.lock_preferred.get(&ga) {
                if version_matches(requirement, version) {
                    return Ok(version.clone());
                }
            }
        }
        let cache_key = (
            group.to_owned(),
            artifact.to_owned(),
            requirement.to_owned(),
        );
        if let Some(version) = self.requirement_cache.get(&cache_key) {
            return Ok(version.clone());
        }
        let version = self
            .client
            .resolve_version_requirement(group, artifact, requirement)?;
        self.requirement_cache.insert(cache_key, version.clone());
        Ok(version)
    }
}
