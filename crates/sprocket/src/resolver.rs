use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result, anyhow, bail};

use crate::lockfile::{LOCKFILE_VERSION, LockedPackage, Lockfile};
use crate::manifest::{Exclusion, Manifest, NormalizedDependency};
use crate::pom::{self, EffectivePom, MavenScope, RawPom};
use crate::repository::{RepositoryClient, packaging_artifact, sha256_file};
use crate::ui::Ui;
use crate::version::{compare_versions, is_dynamic_requirement, version_matches};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Scope {
    Compile,
    Runtime,
    Test,
    Provided,
    Processor,
}

impl Scope {
    fn from_manifest(raw: Option<&str>, default: Self) -> Result<Self> {
        let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(default);
        };
        let normalized = raw.to_ascii_lowercase().replace(['-', '_'], "");
        match normalized.as_str() {
            "compile" | "implementation" | "api" => Ok(Self::Compile),
            "runtime" | "runtimeonly" => Ok(Self::Runtime),
            "test" | "testimplementation" | "testruntimeonly" | "testcompile"
            | "testcompileonly" => Ok(Self::Test),
            "provided" | "compileonly" => Ok(Self::Provided),
            "annotationprocessor"
            | "processor"
            | "build"
            | "builddependency"
            | "testannotationprocessor" => Ok(Self::Processor),
            _ => bail!(
                "invalid dependency scope `{raw}`: expected compile, runtime, test, provided, or annotationProcessor"
            ),
        }
    }
}

pub(crate) const fn propagate_scope(parent: Scope, dependency_scope: MavenScope) -> Option<Scope> {
    match parent {
        Scope::Compile => match dependency_scope {
            MavenScope::Compile => Some(Scope::Compile),
            MavenScope::Runtime => Some(Scope::Runtime),
            _ => None,
        },
        Scope::Runtime => match dependency_scope {
            MavenScope::Compile | MavenScope::Runtime => Some(Scope::Runtime),
            _ => None,
        },
        Scope::Test => match dependency_scope {
            MavenScope::Compile | MavenScope::Runtime => Some(Scope::Test),
            _ => None,
        },
        Scope::Provided => match dependency_scope {
            MavenScope::Compile => Some(Scope::Provided),
            _ => None,
        },
        Scope::Processor => match dependency_scope {
            MavenScope::Compile | MavenScope::Runtime => Some(Scope::Processor),
            _ => None,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DependencySection {
    Normal,
    Dev,
    Build,
}

#[derive(Debug, Clone)]
pub(crate) struct InternalRequirement {
    pub(crate) member: String,
    pub(crate) scope: Scope,
    pub(crate) transitive: bool,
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
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) requirement: String,
    pub(crate) version: String,
    pub(crate) scope: Scope,
    pub(crate) exclusions: Vec<Exclusion>,
    pub(crate) transitive: bool,
    force: bool,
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
                let member = member_roots.get(&canonical_dir).cloned().ok_or_else(|| {
                    anyhow!(
                        "path dependency `{path}` in [{section_name}] does not point to a workspace member"
                    )
                })?;
                result.internal.push(InternalRequirement {
                    member,
                    scope,
                    transitive: dependency.transitive,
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

    fn load_effective(
        &mut self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<Rc<EffectivePom>> {
        let key = (group.to_owned(), artifact.to_owned(), version.to_owned());
        if let Some(pom) = self.effective_cache.get(&key) {
            return Ok(Rc::clone(pom));
        }
        if self.load_stack.contains(&key) {
            let chain = self
                .load_stack
                .iter()
                .map(|(g, a, v)| format!("{g}:{a}:{v}"))
                .chain(std::iter::once(format!("{group}:{artifact}:{version}")))
                .collect::<Vec<_>>()
                .join(" -> ");
            bail!("cyclic POM reference detected: {chain}");
        }
        self.load_stack.push(key.clone());
        let result = self.load_effective_inner(group, artifact, version);
        self.load_stack.pop();
        let pom = Rc::new(result?);
        self.effective_cache.insert(key, Rc::clone(&pom));
        Ok(pom)
    }

    fn load_effective_inner(
        &mut self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<EffectivePom> {
        let raw = match self
            .client
            .fetch_pom(group, artifact, version)
            .with_context(|| format!("failed to fetch POM for {group}:{artifact}:{version}"))?
        {
            Some(file) => {
                let xml = std::fs::read_to_string(&file.path)
                    .with_context(|| format!("failed to read POM `{}`", file.path.display()))?;
                RawPom::parse(&xml).with_context(|| {
                    format!("failed to parse POM for {group}:{artifact}:{version}")
                })?
            }
            None => RawPom {
                group_id: Some(group.to_owned()),
                artifact_id: Some(artifact.to_owned()),
                version: Some(version.to_owned()),
                packaging: Some("jar".to_owned()),
                ..RawPom::default()
            },
        };

        let parent = if let Some(parent_ref) = &raw.parent {
            let mut properties = raw.properties.clone();
            if let Some(group_id) = &raw.group_id {
                properties.insert("project.groupId".to_owned(), group_id.clone());
            }
            if let Some(artifact_id) = &raw.artifact_id {
                properties.insert("project.artifactId".to_owned(), artifact_id.clone());
            }
            if let Some(version) = &raw.version {
                properties.insert("project.version".to_owned(), version.clone());
            }
            let parent_group = pom::interpolate(&parent_ref.group_id, &properties);
            let parent_artifact = pom::interpolate(&parent_ref.artifact_id, &properties);
            let parent_version = pom::interpolate(&parent_ref.version, &properties);
            Some(
                self.load_effective(&parent_group, &parent_artifact, &parent_version)
                    .with_context(|| {
                        format!(
                            "failed to load parent POM {parent_group}:{parent_artifact}:{parent_version} of {group}:{artifact}:{version}"
                        )
                    })?,
            )
        } else {
            None
        };

        let mut load_bom =
            |bom_group: &str, bom_artifact: &str, bom_version: &str| -> Result<EffectivePom> {
                let pom = self.load_effective(bom_group, bom_artifact, bom_version)?;
                Ok((*pom).clone())
            };
        pom::build_effective(&raw, parent.as_deref(), &mut load_bom).with_context(|| {
            format!("failed to build effective POM for {group}:{artifact}:{version}")
        })
    }

    fn canonicalize(
        &mut self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<(String, String, String)> {
        let original = (group.to_owned(), artifact.to_owned(), version.to_owned());
        let mut current = original.clone();
        let mut seen = HashSet::new();
        loop {
            if !seen.insert(current.clone()) {
                bail!(
                    "cyclic POM relocation detected at {}:{}:{}",
                    current.0,
                    current.1,
                    current.2
                );
            }
            let effective = self.load_effective(&current.0, &current.1, &current.2)?;
            if let Some((new_group, new_artifact, new_version)) = &effective.relocation {
                if (new_group, new_artifact, new_version) != (&current.0, &current.1, &current.2) {
                    current = (new_group.clone(), new_artifact.clone(), new_version.clone());
                    continue;
                }
            }
            let original_ga = format!("{}:{}", original.0, original.1);
            let current_ga = format!("{}:{}", current.0, current.1);
            if original_ga != current_ga {
                self.relocations.insert(original_ga, current_ga);
            }
            return Ok(current);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn resolve_fixed_point(
        &mut self,
        direct: &mut [DirectRequirement],
    ) -> Result<(BTreeMap<String, String>, BTreeMap<String, EffectivePom>)> {
        for requirement in direct.iter_mut() {
            requirement.version = self.resolve_requirement(
                &requirement.group,
                &requirement.artifact,
                &requirement.requirement,
                true,
            )?;
            let (group, artifact, version) = self.canonicalize(
                &requirement.group,
                &requirement.artifact,
                &requirement.version,
            )?;
            requirement.group = group;
            requirement.artifact = artifact;
            requirement.version = version;
        }

        let mut forced = BTreeMap::new();
        for requirement in direct.iter() {
            if requirement.force {
                forced.insert(requirement.ga(), requirement.version.clone());
            }
        }

        let mut selected: BTreeMap<String, String> = BTreeMap::new();
        let mut converged = false;
        for _iteration in 0..128 {
            let mut constraints: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut visited: HashSet<VisitedState> = HashSet::new();
            let mut queue: VecDeque<TraversalState> = VecDeque::new();

            for requirement in direct.iter() {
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
                let effective =
                    self.load_effective(&state.group, &state.artifact, &state.version)?;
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
                    let Some(child_scope) = propagate_scope(state.scope, dependency.scope) else {
                        continue;
                    };
                    let child_version = self.resolve_requirement(
                        &dependency.group_id,
                        &dependency.artifact_id,
                        &dependency.version,
                        false,
                    )?;
                    let (child_group, child_artifact, child_version) = self.canonicalize(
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
            }

            let mut new_selected = BTreeMap::new();
            for (ga, requirements) in &constraints {
                let version = if let Some(forced_version) = forced.get(ga) {
                    forced_version.clone()
                } else {
                    requirements
                        .iter()
                        .max_by(|left, right| compare_versions(left, right))
                        .cloned()
                        .ok_or_else(|| anyhow!("no version requirements for `{ga}`"))?
                };
                new_selected.insert(ga.clone(), version);
            }
            for (ga, version) in &forced {
                if constraints.contains_key(ga) {
                    new_selected.insert(ga.clone(), version.clone());
                }
            }
            if new_selected == selected {
                converged = true;
                break;
            }
            selected = new_selected;
        }
        if !converged {
            bail!("dependency resolution did not converge after 128 iterations");
        }

        let mut poms = BTreeMap::new();
        for (ga, version) in &selected {
            let (group, artifact) = ga
                .split_once(':')
                .ok_or_else(|| anyhow!("invalid dependency key `{ga}`"))?;
            let effective = self.load_effective(group, artifact, version)?;
            poms.insert(ga.clone(), (*effective).clone());
        }

        Ok((selected, poms))
    }

    #[allow(clippy::too_many_lines)]
    fn build_workspace_lockfile(
        &self,
        members: &BTreeMap<String, (String, MemberRequirements)>,
        ranges: &[(String, usize, usize)],
        all_external: &[DirectRequirement],
        selected: &BTreeMap<String, String>,
        poms: &BTreeMap<String, EffectivePom>,
    ) -> Result<Lockfile> {
        let mut packages = Vec::with_capacity(selected.len() + members.len());
        for (name, (version, requirements)) in members {
            let mut dependencies: Vec<String> = requirements
                .internal
                .iter()
                .map(|requirement| requirement.member.clone())
                .collect();
            if let Some((_, start, end)) = ranges
                .iter()
                .find(|(member_name, _, _)| member_name == name)
            {
                dependencies.extend(all_external[*start..*end].iter().map(DirectRequirement::ga));
            }
            dependencies.sort();
            dependencies.dedup();
            packages.push(LockedPackage {
                name: name.clone(),
                version: version.clone(),
                source: None,
                checksum: None,
                dependencies,
            });
        }

        for (ga, version) in selected {
            let (group, artifact) = ga
                .split_once(':')
                .ok_or_else(|| anyhow!("invalid dependency key `{ga}`"))?;
            let effective = poms
                .get(ga)
                .ok_or_else(|| anyhow!("missing effective POM for `{ga}`"))?;
            let source;
            let mut checksum = None;
            if let Some((extension, classifier)) = packaging_artifact(&effective.packaging) {
                let file = self
                    .client
                    .ensure_artifact(
                        group,
                        artifact,
                        version,
                        classifier.as_deref(),
                        &extension,
                        true,
                    )
                    .with_context(|| {
                        format!("failed to download artifact {group}:{artifact}:{version}")
                    })?;
                checksum =
                    Some(sha256_file(&file.path).with_context(|| {
                        format!("failed to checksum `{}`", file.path.display())
                    })?);
                source = Some(format!("registry+{}", file.repository));
            } else {
                source = self
                    .client
                    .source_for_cached(group, artifact, version, None, "pom")
                    .map(|repository| format!("registry+{repository}"));
            }

            let mut dependencies: Vec<String> = effective
                .dependencies
                .iter()
                .filter(|dependency| !dependency.optional)
                .filter(|dependency| {
                    matches!(dependency.scope, MavenScope::Compile | MavenScope::Runtime)
                })
                .map(|dependency| {
                    let ga = format!("{}:{}", dependency.group_id, dependency.artifact_id);
                    self.relocations.get(&ga).cloned().unwrap_or(ga)
                })
                .filter(|dependency| selected.contains_key(dependency))
                .collect();
            dependencies.sort();
            dependencies.dedup();

            packages.push(LockedPackage {
                name: ga.clone(),
                version: version.clone(),
                source,
                checksum,
                dependencies,
            });
        }

        Ok(Lockfile {
            version: LOCKFILE_VERSION,
            packages,
        })
    }

    fn prefetch_junit_launcher(&self, selected: &BTreeMap<String, String>) {
        let has_jupiter = selected
            .keys()
            .any(|name| name.starts_with("org.junit.jupiter:"));
        if !has_jupiter || selected.contains_key("org.junit.platform:junit-platform-launcher") {
            return;
        }
        let platform_version = selected
            .iter()
            .find(|(name, _)| name.starts_with("org.junit.platform:"))
            .map(|(_, version)| version.clone())
            .or_else(|| {
                selected
                    .get("org.junit.jupiter:junit-jupiter-api")
                    .and_then(|version| version.strip_prefix("5."))
                    .map(|rest| format!("1.{rest}"))
            });
        if let Some(version) = platform_version {
            let _ = self.client.ensure_artifact(
                "org.junit.platform",
                "junit-platform-launcher",
                &version,
                None,
                "jar",
                false,
            );
        }
    }

    #[allow(clippy::too_many_lines)]
    fn finish_workspace_resolution(
        &mut self,
        members: &BTreeMap<String, (String, MemberRequirements)>,
        existing_lock: Option<&Lockfile>,
    ) -> Result<Resolution> {
        let mut all_external = Vec::new();
        let mut ranges = Vec::with_capacity(members.len());
        for (name, (_, requirements)) in members {
            let start = all_external.len();
            all_external.extend(requirements.external.clone());
            let end = all_external.len();
            ranges.push((name.clone(), start, end));
        }
        let (selected, poms) = self.resolve_fixed_point(&mut all_external)?;
        let lockfile =
            self.build_workspace_lockfile(members, &ranges, &all_external, &selected, &poms)?;
        self.prefetch_junit_launcher(&selected);
        let lock_changed = existing_lock != Some(&lockfile);

        let mut member_map = BTreeMap::new();
        for (name, start, end) in &ranges {
            let (_, requirements) = members
                .get(name)
                .ok_or_else(|| anyhow!("missing member requirements for `{name}`"))?;
            let mut requirements = requirements.clone();
            requirements.external = all_external[*start..*end].to_vec();
            member_map.insert(name.clone(), requirements);
        }

        Ok(Resolution {
            lockfile,
            lock_changed,
            poms,
            relocations: self.relocations.clone(),
            members: member_map,
        })
    }
}

pub(crate) fn resolve_workspace(
    workspace: &crate::workspace::Workspace,
    existing_lock: Option<&Lockfile>,
    options: ResolveOptions,
    ui: Ui,
) -> Result<Resolution> {
    let client = RepositoryClient::new(workspace.repositories.clone(), options.offline, ui);
    let mut resolver = Resolver::new(client, existing_lock, options.update);
    let member_roots: BTreeMap<PathBuf, String> = workspace
        .members
        .iter()
        .map(|member| (member.root.clone(), member.manifest.package.name.clone()))
        .collect();
    let mut member_inputs = BTreeMap::new();
    for member in &workspace.members {
        let requirements =
            collect_member_requirements(&member.manifest, &member.root, &member_roots)
                .with_context(|| {
                    format!(
                        "failed to collect dependencies for workspace member `{}`",
                        member.manifest.package.name
                    )
                })?;
        member_inputs.insert(
            member.manifest.package.name.clone(),
            (member.manifest.package.version.clone(), requirements),
        );
    }
    let spinner = ui.spinner("Resolving dependencies");
    let result = resolver.finish_workspace_resolution(&member_inputs, existing_lock);
    spinner.finish_and_clear();
    let resolution = result?;
    if ui.verbose > 0 {
        ui.verbose(&format!(
            "resolved {} packages",
            resolution
                .lockfile
                .packages
                .iter()
                .filter(|p| !p.is_root())
                .count()
        ));
    }
    Ok(resolution)
}
