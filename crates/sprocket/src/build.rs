use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use crate::classpath::{ClasspathEntry, Classpaths, compute_classpaths};
use crate::lockfile::Lockfile;
use crate::manifest::Manifest;
use crate::repository::{RepositoryClient, artifact_details, packaging_artifact, sha256_file};
use crate::resolver::{
    DependencySection, Resolution, ResolveOptions, collect_member_requirements, resolve_workspace,
};
use crate::ui::Ui;
use crate::workspace::Workspace;

const PROFILE_DEV: &str = "debug";
const PROFILE_RELEASE: &str = "release";

#[derive(Debug, Clone)]
pub(crate) struct Project {
    pub(crate) root: PathBuf,
    pub(crate) manifest_path: PathBuf,
    pub(crate) manifest: Manifest,
    target_dir: PathBuf,
    pub(crate) repositories: Vec<String>,
    pub(crate) namespaced: bool,
}

impl Project {
    #[allow(clippy::too_many_arguments)]
    pub(crate) const fn new_member(
        root: PathBuf,
        manifest_path: PathBuf,
        manifest: Manifest,
        target_dir: PathBuf,
        namespaced: bool,
    ) -> Self {
        Self {
            root,
            manifest_path,
            manifest,
            target_dir,
            repositories: Vec::new(),
            namespaced,
        }
    }

    fn global_profile_dir(&self, release: bool) -> PathBuf {
        self.target_dir.join(if release {
            PROFILE_RELEASE
        } else {
            PROFILE_DEV
        })
    }

    pub(crate) fn work_dir(&self, release: bool) -> PathBuf {
        let profile_dir = self.global_profile_dir(release);
        if self.namespaced {
            profile_dir.join(&self.manifest.package.name)
        } else {
            profile_dir
        }
    }

    fn main_source_files(&self) -> Result<Vec<PathBuf>> {
        collect_files(&self.manifest.main_source_roots(&self.root), &["java"])
    }

    fn main_resource_files(&self) -> Result<Vec<(PathBuf, PathBuf)>> {
        collect_resource_files(&self.manifest.main_resource_roots(&self.root))
    }

    pub(crate) fn test_source_files(&self) -> Result<Vec<PathBuf>> {
        collect_files(&self.manifest.test_source_roots(&self.root), &["java"])
    }

    pub(crate) fn test_resource_files(&self) -> Result<Vec<(PathBuf, PathBuf)>> {
        collect_resource_files(&self.manifest.test_resource_roots(&self.root))
    }
}

fn collect_files(roots: &[PathBuf], extensions: &[&str]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        if root.is_file() {
            if has_extension(root, extensions) {
                files.push(root.clone());
            }
            continue;
        }
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", root.display()))?;
            if entry.file_type().is_file() && has_extension(entry.path(), extensions) {
                files.push(entry.path().to_path_buf());
            }
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

fn collect_resource_files(roots: &[PathBuf]) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut files = Vec::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        if root.is_file() {
            let name = root
                .file_name()
                .map_or_else(|| PathBuf::from("resource"), PathBuf::from);
            files.push((root.clone(), name));
            continue;
        }
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", root.display()))?;
            if entry.file_type().is_file() {
                let relative = entry.path().strip_prefix(root).map_or_else(
                    |_| {
                        entry
                            .path()
                            .file_name()
                            .map(PathBuf::from)
                            .unwrap_or_default()
                    },
                    Path::to_path_buf,
                );
                files.push((entry.path().to_path_buf(), relative));
            }
        }
    }
    files.sort_by(|left, right| left.1.cmp(&right.1));
    Ok(files)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ResolveFlags {
    pub(crate) offline: bool,
    pub(crate) locked: bool,
    pub(crate) update: bool,
}

pub(crate) fn resolve_workspace_project(
    workspace: &Workspace,
    flags: ResolveFlags,
    ui: Ui,
    write_lock: bool,
) -> Result<Resolution> {
    let existing = Lockfile::load(&workspace.lock_path)?;
    if flags.locked
        && let Some(existing) = &existing
    {
        let member_roots: std::collections::BTreeMap<PathBuf, String> = workspace
            .members
            .iter()
            .map(|member| (member.root.clone(), member.manifest.package.name.clone()))
            .collect();
        for member in &workspace.members {
            let name = &member.manifest.package.name;
            let version = &member.manifest.package.version;
            if !existing.packages.iter().any(|package| {
                package.is_root() && package.name == *name && package.version == *version
            }) {
                bail!(
                    "the lock file `{}` needs to be updated but --locked was passed to prevent this",
                    workspace.lock_path.display()
                );
            }
            let requirements =
                collect_member_requirements(&member.manifest, &member.root, &member_roots)?;
            for requirement in &requirements.external {
                if crate::version::is_dynamic_requirement(&requirement.requirement) {
                    continue;
                }
                let ga = requirement.ga();
                match existing.find(&ga) {
                    Some(package) if package.version == requirement.version => {}
                    _ => bail!(
                        "the lock file `{}` needs to be updated but --locked was passed to prevent this",
                        workspace.lock_path.display()
                    ),
                }
            }
            for requirement in &requirements.internal {
                if workspace.member_by_name(&requirement.member).is_none() {
                    bail!(
                        "path dependency `{}` of `{name}` is not a workspace member",
                        requirement.member
                    );
                }
            }
        }
    }
    let resolution = resolve_workspace(
        workspace,
        existing.as_ref(),
        ResolveOptions {
            offline: flags.offline,
            update: flags.update,
        },
        ui,
    )?;
    if resolution.lock_changed {
        if flags.locked {
            bail!(
                "the lock file `{}` needs to be updated but --locked was passed to prevent this",
                workspace.lock_path.display()
            );
        }
        if write_lock {
            let packages = resolution
                .lockfile
                .packages
                .iter()
                .filter(|package| !package.is_root())
                .count();
            if packages > 0 {
                ui.status(
                    "Locking",
                    &format!(
                        "{packages} package{} to latest compatible versions",
                        if packages == 1 { "" } else { "s" }
                    ),
                );
            }
            resolution.lockfile.write(&workspace.lock_path)?;
        }
    }
    Ok(resolution)
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct BuildFlags {
    pub(crate) release: bool,
    pub(crate) offline: bool,
    pub(crate) locked: bool,
    pub(crate) check_only: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct BuildResult {
    pub(crate) profile_dir: PathBuf,
    pub(crate) classes_dir: PathBuf,
    pub(crate) jar_path: PathBuf,
    pub(crate) classpaths: Classpaths,
    pub(crate) fresh: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct WorkspaceBuild {
    pub(crate) resolution: Resolution,
    pub(crate) results: BTreeMap<String, BuildResult>,
    pub(crate) artifacts: BTreeMap<String, PathBuf>,
}

#[allow(clippy::too_many_lines)]
fn build_package_resolved(
    project: &Project,
    workspace: &Workspace,
    resolution: &Resolution,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
    flags: BuildFlags,
    ui: Ui,
) -> Result<BuildResult> {
    let classpaths = compute_classpaths(project, workspace, resolution)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), flags.offline, ui);

    let global_profile_dir = project.global_profile_dir(flags.release);
    let work_dir = project.work_dir(flags.release);
    let output_dir = if flags.check_only {
        work_dir.join("check")
    } else {
        work_dir.join("classes")
    };
    let jar_path = global_profile_dir.join(format!("{}.jar", project.manifest.lib_name()));
    let generated_dir = work_dir.join("generated-sources");
    let fingerprint_dir = work_dir.join(".sprocket");

    let source_files = project.main_source_files()?;
    if source_files.is_empty() {
        let roots = project
            .manifest
            .main_source_roots(&project.root)
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        bail!("no Java source files found (looked in {roots})");
    }
    let resource_files = project.main_resource_files()?;
    let compile_jars = materialize_classpath(
        resolution,
        &classpaths.compile,
        &client,
        true,
        workspace_artifacts,
    )?;
    let processor_jars = materialize_classpath(
        resolution,
        &classpaths.processor,
        &client,
        true,
        workspace_artifacts,
    )?;

    let release = project
        .manifest
        .package
        .java_release(&project.manifest.build)?;
    let encoding = project
        .manifest
        .build
        .encoding
        .clone()
        .unwrap_or_else(|| "UTF-8".to_owned());
    let fingerprint = compute_fingerprint(
        project,
        flags.release,
        flags.check_only,
        resolution,
        &classpaths.compile,
        &classpaths.processor,
        &source_files,
        &resource_files,
        release.as_deref(),
        &encoding,
        workspace_artifacts,
    )?;

    let fingerprint_file = fingerprint_dir.join(if flags.check_only {
        "fingerprint-check"
    } else {
        "fingerprint-main"
    });
    let previous_fingerprint = std::fs::read_to_string(&fingerprint_file).ok();
    let output_exists = output_dir.is_dir() && directory_has_entries(&output_dir);
    let fresh = previous_fingerprint.as_deref() == Some(fingerprint.as_str()) && output_exists;

    if !fresh {
        if flags.check_only {
            ui.status(
                "Checking",
                &format!(
                    "{} v{} ({})",
                    project.manifest.package.name,
                    project.manifest.package.version,
                    project.root.display()
                ),
            );
        } else {
            ui.status(
                "Compiling",
                &format!(
                    "{} v{} ({})",
                    project.manifest.package.name,
                    project.manifest.package.version,
                    project.root.display()
                ),
            );
        }
        if output_dir.exists() {
            std::fs::remove_dir_all(&output_dir).with_context(|| {
                format!(
                    "failed to clean output directory `{}`",
                    output_dir.display()
                )
            })?;
        }
        std::fs::create_dir_all(&output_dir).with_context(|| {
            format!(
                "failed to create output directory `{}`",
                output_dir.display()
            )
        })?;
        if generated_dir.exists() {
            std::fs::remove_dir_all(&generated_dir).ok();
        }
        std::fs::create_dir_all(&generated_dir).with_context(|| {
            format!(
                "failed to create generated sources directory `{}`",
                generated_dir.display()
            )
        })?;

        let mut extra_args = manifest_javac_args(project);
        if project.manifest.build.parameters.unwrap_or(true) {
            extra_args.push("-parameters".to_owned());
        }
        let module_path = source_files.iter().any(|path| {
            path.file_name()
                .is_some_and(|name| name == "module-info.java")
        });
        run_javac(
            project,
            ui,
            &JavacInvocation {
                output_dir: &output_dir,
                generated_dir: Some(&generated_dir),
                source_files: &source_files,
                classpath: &compile_jars,
                processor_path: &processor_jars,
                encoding: &encoding,
                release: release.as_deref(),
                debug_info: !flags.release,
                extra_args: &extra_args,
                module_path,
                arg_file_name: if flags.check_only {
                    "javac-check.args"
                } else {
                    "javac-main.args"
                },
            },
        )?;

        copy_resources(&resource_files, &output_dir)?;
        std::fs::create_dir_all(&fingerprint_dir).with_context(|| {
            format!(
                "failed to create fingerprint directory `{}`",
                fingerprint_dir.display()
            )
        })?;
        std::fs::write(&fingerprint_file, &fingerprint).with_context(|| {
            format!(
                "failed to write fingerprint `{}`",
                fingerprint_file.display()
            )
        })?;
    }

    let mut fresh = fresh;
    if !flags.check_only {
        let jar_fingerprint_file = fingerprint_dir.join("fingerprint-jar");
        let previous_jar_fingerprint = std::fs::read_to_string(&jar_fingerprint_file).ok();
        let jar_fresh =
            jar_path.is_file() && previous_jar_fingerprint.as_deref() == Some(fingerprint.as_str());
        if !jar_fresh {
            let main_class = resolve_jar_main_class(project);
            create_jar(&output_dir, &jar_path, main_class.as_deref())
                .with_context(|| format!("failed to create jar `{}`", jar_path.display()))?;
            std::fs::create_dir_all(&fingerprint_dir).ok();
            std::fs::write(&jar_fingerprint_file, &fingerprint).with_context(|| {
                format!(
                    "failed to write jar fingerprint `{}`",
                    jar_fingerprint_file.display()
                )
            })?;
            fresh = false;
        }
    }

    Ok(BuildResult {
        profile_dir: work_dir,
        classes_dir: output_dir,
        jar_path,
        classpaths,
        fresh,
    })
}

fn build_order(
    workspace: &Workspace,
    resolution: &Resolution,
    selected: &[usize],
    include_dev_dependencies: bool,
) -> Result<Vec<usize>> {
    let selected_set: BTreeSet<usize> = selected.iter().copied().collect();
    let mut state = vec![0_u8; workspace.members.len()];
    let mut order = Vec::new();
    for &index in selected {
        visit_build_member(
            workspace,
            resolution,
            index,
            include_dev_dependencies,
            &selected_set,
            &mut state,
            &mut order,
        )?;
    }
    Ok(order)
}

#[allow(clippy::too_many_arguments)]
fn visit_build_member(
    workspace: &Workspace,
    resolution: &Resolution,
    index: usize,
    include_dev_dependencies: bool,
    selected: &BTreeSet<usize>,
    state: &mut [u8],
    order: &mut Vec<usize>,
) -> Result<()> {
    match state[index] {
        2 => return Ok(()),
        1 => {
            let name = &workspace.members[index].manifest.package.name;
            bail!("cyclic workspace dependency involving `{name}`");
        }
        _ => {}
    }
    state[index] = 1;
    let member = &workspace.members[index];
    let name = &member.manifest.package.name;
    let requirements = resolution.members.get(name).ok_or_else(|| {
        anyhow!("workspace member `{name}` is missing from dependency resolution")
    })?;
    let include_all_sections = include_dev_dependencies && selected.contains(&index);
    for requirement in &requirements.internal {
        if !include_all_sections && requirement.section != DependencySection::Normal {
            continue;
        }
        let target = workspace
            .member_index_by_name(&requirement.member)
            .ok_or_else(|| {
                anyhow!(
                    "path dependency `{}` of `{name}` is not a workspace member",
                    requirement.member
                )
            })?;
        visit_build_member(
            workspace,
            resolution,
            target,
            include_dev_dependencies,
            selected,
            state,
            order,
        )?;
    }
    state[index] = 2;
    order.push(index);
    Ok(())
}

pub(crate) fn build_workspace_members(
    workspace: &Workspace,
    selected: &[usize],
    flags: BuildFlags,
    include_dev_dependencies: bool,
    ui: Ui,
) -> Result<WorkspaceBuild> {
    let resolution = resolve_workspace_project(
        workspace,
        ResolveFlags {
            offline: flags.offline,
            locked: flags.locked,
            update: false,
        },
        ui,
        true,
    )?;
    let order = build_order(workspace, &resolution, selected, include_dev_dependencies)?;
    let mut artifacts = BTreeMap::new();
    let mut results = BTreeMap::new();
    for index in order {
        let project = &workspace.members[index];
        let result =
            build_package_resolved(project, workspace, &resolution, &artifacts, flags, ui)?;
        let artifact_path = if flags.check_only {
            result.classes_dir.clone()
        } else {
            result.jar_path.clone()
        };
        artifacts.insert(project.manifest.package.name.clone(), artifact_path);
        results.insert(project.manifest.package.name.clone(), result);
    }
    Ok(WorkspaceBuild {
        resolution,
        results,
        artifacts,
    })
}

fn directory_has_entries(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_some())
}

fn manifest_javac_args(project: &Project) -> Vec<String> {
    project.manifest.build.javac_args.clone()
}

#[allow(clippy::too_many_arguments)]
fn compute_fingerprint(
    project: &Project,
    release_profile: bool,
    check_only: bool,
    resolution: &Resolution,
    compile_entries: &[ClasspathEntry],
    processor_entries: &[ClasspathEntry],
    source_files: &[PathBuf],
    resource_files: &[(PathBuf, PathBuf)],
    release: Option<&str>,
    encoding: &str,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<String> {
    let mut hasher = Sha256::new();
    hash_part(&mut hasher, "sprocket-build-fingerprint-v1");
    hash_part(&mut hasher, if check_only { "check" } else { "compile" });
    hash_part(&mut hasher, if release_profile { "release" } else { "dev" });
    hash_part(&mut hasher, &project.manifest.package.name);
    hash_part(&mut hasher, &project.manifest.package.version);
    hash_part(&mut hasher, project.manifest.lib_name());
    hash_part(
        &mut hasher,
        resolve_jar_main_class(project).as_deref().unwrap_or(""),
    );
    hash_part(&mut hasher, release.unwrap_or(""));
    hash_part(&mut hasher, encoding);
    hash_part(
        &mut hasher,
        if project.manifest.build.parameters.unwrap_or(true) {
            "parameters"
        } else {
            ""
        },
    );
    for arg in &project.manifest.build.javac_args {
        hash_part(&mut hasher, arg);
    }
    for entry in compile_entries {
        hash_part(&mut hasher, "compile");
        hash_entry(&mut hasher, entry, resolution, workspace_artifacts)?;
    }
    for entry in processor_entries {
        hash_part(&mut hasher, "processor");
        hash_entry(&mut hasher, entry, resolution, workspace_artifacts)?;
    }
    for (path, relative) in resource_files {
        hash_part(&mut hasher, "resource");
        hash_part(&mut hasher, &relative.to_string_lossy());
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read resource `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    for path in source_files {
        hash_part(&mut hasher, "source");
        let relative = path
            .strip_prefix(&project.root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        hash_part(&mut hasher, &relative);
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read source `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub(crate) fn hash_path_content(hasher: &mut Sha256, path: &Path) -> Result<()> {
    if path.is_file() {
        let bytes =
            std::fs::read(path).with_context(|| format!("failed to read `{}`", path.display()))?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    } else if path.is_dir() {
        for entry in WalkDir::new(path).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("failed to walk `{}`", path.display()))?;
            if entry.file_type().is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(path)
                    .unwrap_or_else(|_| entry.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                hash_part(hasher, &relative);
                let bytes = std::fs::read(entry.path())
                    .with_context(|| format!("failed to read `{}`", entry.path().display()))?;
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(&bytes);
            }
        }
    }
    Ok(())
}

fn hash_part(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}

fn hash_entry(
    hasher: &mut Sha256,
    entry: &ClasspathEntry,
    resolution: &Resolution,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<()> {
    hash_part(hasher, &entry.group);
    hash_part(hasher, &entry.artifact);
    hash_part(hasher, &entry.version);
    hash_part(hasher, &entry.kind);
    hash_part(hasher, entry.classifier.as_deref().unwrap_or(""));
    if let Some(member) = &entry.workspace_member {
        hash_part(hasher, "workspace");
        hash_part(hasher, member);
        if let Some(path) = workspace_artifacts.get(member) {
            hash_part(hasher, &path.to_string_lossy());
            hash_path_content(hasher, path)?;
        }
    } else if let Some(package) = resolution
        .lockfile
        .find(&format!("{}:{}", entry.group, entry.artifact))
    {
        hash_part(hasher, package.checksum.as_deref().unwrap_or(""));
    }
    Ok(())
}

pub(crate) fn materialize_classpath(
    resolution: &Resolution,
    entries: &[ClasspathEntry],
    client: &RepositoryClient,
    show_progress: bool,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in entries {
        if let Some(member) = &entry.workspace_member {
            let path = workspace_artifacts
                .get(member)
                .ok_or_else(|| anyhow!("workspace dependency `{member}` has not been built"))?;
            if seen.insert(path.clone()) {
                paths.push(path.clone());
            }
            continue;
        }
        let ga = entry.ga();
        let locked = resolution
            .lockfile
            .find(&ga)
            .ok_or_else(|| anyhow!("package `{ga}` is missing from lock file"))?;
        let Some((extension, classifier)) =
            artifact_details(&entry.kind, entry.classifier.as_deref())
        else {
            continue;
        };
        let file = client
            .ensure_artifact(
                &entry.group,
                &entry.artifact,
                &locked.version,
                classifier.as_deref(),
                &extension,
                show_progress,
            )
            .with_context(|| format!("failed to download artifact `{ga}:{}`", locked.version))?;
        let is_main_artifact = resolution.poms.get(&ga).is_some_and(|pom| {
            packaging_artifact(&pom.packaging).is_some_and(|(main_ext, main_classifier)| {
                main_ext == extension && main_classifier == classifier
            })
        });
        if is_main_artifact {
            if let Some(expected) = &locked.checksum {
                let actual = sha256_file(&file.path)
                    .with_context(|| format!("failed to checksum `{}`", file.path.display()))?;
                if &actual != expected {
                    bail!(
                        "checksum for `{ga}:{}` changed between lock file and downloaded artifact\n  expected: {expected}\n  actual:   {actual}\n\nThe cached artifact may be corrupt; remove `{}` and try again.",
                        locked.version,
                        file.path.display()
                    );
                }
            }
        }
        if seen.insert(file.path.clone()) {
            paths.push(file.path);
        }
    }
    Ok(paths)
}

pub(crate) struct JavacInvocation<'a> {
    pub(crate) output_dir: &'a Path,
    pub(crate) generated_dir: Option<&'a Path>,
    pub(crate) source_files: &'a [PathBuf],
    pub(crate) classpath: &'a [PathBuf],
    pub(crate) processor_path: &'a [PathBuf],
    pub(crate) encoding: &'a str,
    pub(crate) release: Option<&'a str>,
    pub(crate) debug_info: bool,
    pub(crate) extra_args: &'a [String],
    pub(crate) module_path: bool,
    pub(crate) arg_file_name: &'a str,
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run_javac(project: &Project, ui: Ui, invocation: &JavacInvocation<'_>) -> Result<()> {
    let tool = jdk_tool("javac", "SPROCKET_JAVAC");
    let arg_file_dir = invocation
        .output_dir
        .parent()
        .unwrap_or(&project.target_dir)
        .join(".sprocket");
    std::fs::create_dir_all(&arg_file_dir).with_context(|| {
        format!(
            "failed to create argument file directory `{}`",
            arg_file_dir.display()
        )
    })?;
    let arg_file = arg_file_dir.join(invocation.arg_file_name);

    let mut args: Vec<String> = vec![
        "-d".to_owned(),
        path_argument(&project.root, invocation.output_dir),
        "-encoding".to_owned(),
        invocation.encoding.to_owned(),
    ];
    if let Some(release) = invocation.release {
        args.push("--release".to_owned());
        args.push(release.to_owned());
    }
    if invocation.debug_info {
        args.push("-g".to_owned());
    }
    if let Some(generated_dir) = invocation.generated_dir {
        std::fs::create_dir_all(generated_dir).ok();
        args.push("-s".to_owned());
        args.push(path_argument(&project.root, generated_dir));
    }
    if !invocation.classpath.is_empty() {
        let joined = join_paths(invocation.classpath)?;
        if invocation.module_path {
            args.push("--module-path".to_owned());
        } else {
            args.push("-classpath".to_owned());
        }
        args.push(joined);
    }
    if !invocation.processor_path.is_empty() {
        let joined = join_paths(invocation.processor_path)?;
        args.push("-processorpath".to_owned());
        args.push(joined);
    }
    for arg in invocation.extra_args {
        args.push(arg.clone());
    }
    for source in invocation.source_files {
        args.push(path_argument(&project.root, source));
    }

    let mut content = String::new();
    for arg in &args {
        content.push_str(&quote_argfile(arg));
        content.push('\n');
    }
    std::fs::write(&arg_file, content)
        .with_context(|| format!("failed to write javac arguments `{}`", arg_file.display()))?;

    if ui.verbose > 0 {
        let mut display = tool.display().to_string();
        for arg in &args {
            display.push(' ');
            if arg.chars().any(char::is_whitespace) {
                display.push('"');
                display.push_str(arg);
                display.push('"');
            } else {
                display.push_str(arg);
            }
        }
        ui.verbose(&format!("Running `{display}`"));
    }

    let output = Command::new(&tool)
        .arg(format!("@{}", arg_file.display()))
        .current_dir(&project.root)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            anyhow!(
                "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `javac` is on PATH or set JAVA_HOME",
                tool.display()
            )
        })?;

    if !output.stdout.is_empty() {
        let _ = std::io::stderr().write_all(&output.stdout);
    }
    if !output.stderr.is_empty() {
        let _ = std::io::stderr().write_all(&output.stderr);
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let errors = stderr
            .lines()
            .chain(stdout.lines())
            .filter(|line| line.contains("error:"))
            .count()
            .max(1);
        bail!(
            "could not compile `{}` (lib) due to {errors} previous error{}",
            project.manifest.package.name,
            if errors == 1 { "" } else { "s" }
        );
    }
    Ok(())
}

fn path_argument(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn join_paths(paths: &[PathBuf]) -> Result<String> {
    let joined = std::env::join_paths(paths)
        .map_err(|error| anyhow!("failed to build classpath: {error}"))?;
    Ok(joined.to_string_lossy().into_owned())
}

fn quote_argfile(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_owned();
    }
    let needs_quotes = arg
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '\\' | '#'));
    if !needs_quotes {
        return arg.to_owned();
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    for ch in arg.chars() {
        match ch {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

fn copy_resources(resources: &[(PathBuf, PathBuf)], output_dir: &Path) -> Result<()> {
    for (source, relative) in resources {
        let destination = output_dir.join(relative);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create resource directory `{}`", parent.display())
            })?;
        }
        std::fs::copy(source, &destination).with_context(|| {
            format!(
                "failed to copy resource `{}` to `{}`",
                source.display(),
                destination.display()
            )
        })?;
    }
    Ok(())
}

fn configured_main_class(manifest: &Manifest) -> Option<String> {
    manifest
        .build
        .main_class
        .clone()
        .or_else(|| manifest.package.main_class.clone())
        .or_else(|| manifest.bin.iter().find_map(|bin| bin.main_class.clone()))
}

fn resolve_jar_main_class(project: &Project) -> Option<String> {
    if let Some(main_class) = configured_main_class(&project.manifest) {
        if project.manifest.bin.len() <= 1
            || project.manifest.package.main_class.is_some()
            || project.manifest.build.main_class.is_some()
        {
            return Some(main_class);
        }
        return None;
    }
    if project.manifest.bin.len() > 1 {
        return None;
    }
    if let Some(bin) = project.manifest.bin.first() {
        if let Some(path) = &bin.path {
            if let Ok(Some((package, class))) = detect_main_in_file(&project.root.join(path)) {
                return Some(join_class_name(package.as_deref(), &class));
            }
        }
        return None;
    }
    let files = project.main_source_files().ok()?;
    let mut mains = Vec::new();
    for file in files {
        if let Ok(Some((package, class))) = detect_main_in_file(&file) {
            mains.push(join_class_name(package.as_deref(), &class));
        }
    }
    mains.sort();
    mains.dedup();
    if mains.len() == 1 { mains.pop() } else { None }
}

fn create_jar(classes_dir: &Path, jar_path: &Path, main_class: Option<&str>) -> Result<()> {
    if let Some(parent) = jar_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create output directory `{}`", parent.display()))?;
    }
    let temp_path = jar_path.with_extension("jar.part");
    let file = std::fs::File::create(&temp_path)
        .with_context(|| format!("failed to create `{}`", temp_path.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let manifest = jar_manifest(main_class);
    zip.start_file("META-INF/MANIFEST.MF", options)
        .context("failed to write jar manifest")?;
    zip.write_all(manifest.as_bytes())
        .context("failed to write jar manifest")?;

    let mut files = Vec::new();
    if classes_dir.is_dir() {
        for entry in WalkDir::new(classes_dir)
            .follow_links(false)
            .sort_by_file_name()
        {
            let entry =
                entry.with_context(|| format!("failed to walk `{}`", classes_dir.display()))?;
            if entry.file_type().is_file() {
                files.push(entry.path().to_path_buf());
            }
        }
    }
    for path in files {
        let relative = path
            .strip_prefix(classes_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if relative.eq_ignore_ascii_case("META-INF/MANIFEST.MF") {
            continue;
        }
        zip.start_file(relative, options)
            .context("failed to add file to jar")?;
        let bytes =
            std::fs::read(&path).with_context(|| format!("failed to read `{}`", path.display()))?;
        zip.write_all(&bytes)
            .with_context(|| format!("failed to write `{}` to jar", path.display()))?;
    }
    zip.finish().context("failed to finish jar")?;
    std::fs::rename(&temp_path, jar_path).with_context(|| {
        format!(
            "failed to move jar `{}` to `{}`",
            temp_path.display(),
            jar_path.display()
        )
    })?;
    Ok(())
}

fn jar_manifest(main_class: Option<&str>) -> String {
    let mut lines = vec!["Manifest-Version: 1.0".to_owned()];
    if let Some(main_class) = main_class {
        lines.push(format!("Main-Class: {main_class}"));
    }
    lines.push(format!(
        "Created-By: Sprocket {}",
        env!("CARGO_PKG_VERSION")
    ));
    let mut out = String::new();
    for line in lines {
        let bytes = line.as_bytes();
        let mut index = 0;
        let mut first = true;
        while index < bytes.len() {
            let max = if first { 70 } else { 69 };
            let end = (index + max).min(bytes.len());
            if !first {
                out.push(' ');
            }
            out.push_str(&String::from_utf8_lossy(&bytes[index..end]));
            out.push_str("\r\n");
            index = end;
            first = false;
        }
    }
    out.push_str("\r\n");
    out
}

pub(crate) fn jdk_tool(name: &str, override_env: &str) -> PathBuf {
    if let Some(value) = std::env::var_os(override_env) {
        return PathBuf::from(value);
    }
    let executable = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(&executable);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    if let Some(java_home) = std::env::var_os("JAVA_HOME") {
        let candidate = Path::new(&java_home).join("bin").join(&executable);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(executable)
}

pub(crate) fn run_main(
    workspace: &Workspace,
    member_index: usize,
    flags: BuildFlags,
    ui: Ui,
    bin: Option<&str>,
    run_args: &[String],
) -> Result<i32> {
    let started = Instant::now();
    let build = build_workspace_members(workspace, &[member_index], flags, false, ui)?;
    ui.finish(if flags.release { "release" } else { "dev" }, started);
    let project = &workspace.members[member_index];
    let member_name = &project.manifest.package.name;
    let result = build
        .results
        .get(member_name)
        .ok_or_else(|| anyhow!("workspace member `{member_name}` was not built"))?;
    let main_class = resolve_main_class(project, bin)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), flags.offline, ui);
    let runtime_files = materialize_classpath(
        &build.resolution,
        &result.classpaths.runtime,
        &client,
        true,
        &build.artifacts,
    )?;
    let mut classpath_entries = vec![result.classes_dir.clone()];
    classpath_entries.extend(runtime_files);
    let classpath = join_paths(&classpath_entries)?;
    let java = jdk_tool("java", "SPROCKET_JAVA");
    let display_classpath = if classpath.chars().count() > 90 {
        let first = classpath_entries
            .first()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        format!("{first}:… ({} entries)", classpath_entries.len())
    } else {
        classpath.clone()
    };
    ui.status(
        "Running",
        &format!(
            "`{} -cp {} {}`",
            java.display(),
            display_classpath,
            main_class
        ),
    );
    if ui.verbose > 0 {
        let mut debug_args = vec!["-cp".to_owned(), classpath.clone(), main_class.clone()];
        debug_args.extend(run_args.iter().cloned());
        ui.verbose(&format!(
            "Running `{} {}`",
            java.display(),
            debug_args.join(" ")
        ));
    }
    let status = Command::new(&java)
        .arg("-cp")
        .arg(&classpath)
        .arg(&main_class)
        .args(run_args)
        .current_dir(&project.root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|error| {
            anyhow!(
                "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `java` is on PATH or set JAVA_HOME",
                java.display()
            )
        })?;
    Ok(exit_code(status))
}

fn exit_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

fn resolve_main_class(project: &Project, bin: Option<&str>) -> Result<String> {
    if let Some(bin_name) = bin {
        let bin_config = project
            .manifest
            .bin
            .iter()
            .find(|candidate| candidate.name.as_deref() == Some(bin_name))
            .ok_or_else(|| {
                anyhow!(
                    "no bin target named `{bin_name}` in package `{}`",
                    project.manifest.package.name
                )
            })?;
        if let Some(main_class) = &bin_config.main_class {
            return Ok(main_class.clone());
        }
        if let Some(path) = &bin_config.path {
            let file = project.root.join(path);
            if let Some((package, class)) = detect_main_in_file(&file)? {
                return Ok(join_class_name(package.as_deref(), &class));
            }
        }
        bail!("bin target `{bin_name}` does not define `main-class` or a Java `path`");
    }
    if let Some(main_class) = configured_main_class(&project.manifest) {
        if project.manifest.bin.len() > 1
            && project.manifest.package.main_class.is_none()
            && project.manifest.build.main_class.is_none()
        {
            bail!(
                "package `{}` defines multiple binaries; select one with `--bin <name>`",
                project.manifest.package.name
            );
        }
        return Ok(main_class);
    }
    if project.manifest.bin.len() > 1 {
        bail!(
            "package `{}` defines multiple binaries; select one with `--bin <name>`",
            project.manifest.package.name
        );
    }
    let files = project.main_source_files()?;
    let mut mains = Vec::new();
    for file in files {
        if let Some((package, class)) = detect_main_in_file(&file)? {
            mains.push(join_class_name(package.as_deref(), &class));
        }
    }
    mains.sort();
    mains.dedup();
    match mains.len() {
        0 => bail!(
            "could not determine which main class to run\n\nhelp: set `main-class` in [package] or add a [[bin]] target with `main-class = \"...\"`"
        ),
        1 => Ok(mains.remove(0)),
        _ => bail!(
            "multiple main classes found: {}\n\nhelp: select one with `--bin` or set `main-class` in [package]",
            mains.join(", ")
        ),
    }
}

fn detect_main_in_file(path: &Path) -> Result<Option<(Option<String>, String)>> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read `{}`", path.display()))?;
    if !contains_main_method(&text) {
        return Ok(None);
    }
    let class = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned();
    if class.is_empty() || class == "package-info" || class == "module-info" {
        return Ok(None);
    }
    let mut package = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("package ") {
            let name = rest.split(';').next().unwrap_or("").trim();
            if !name.is_empty() {
                package = Some(name.to_owned());
            }
            break;
        }
        if !trimmed.starts_with("import ")
            && !trimmed.starts_with("//")
            && !trimmed.starts_with("/*")
        {
            break;
        }
    }
    Ok(Some((package, class)))
}

fn join_class_name(package: Option<&str>, class: &str) -> String {
    match package {
        Some(package) if !package.is_empty() => format!("{package}.{class}"),
        _ => class.to_owned(),
    }
}

fn contains_main_method(text: &str) -> bool {
    let no_block_comments = strip_block_comments(text);
    let lines: Vec<&str> = no_block_comments
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect();
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("main") {
            continue;
        }
        let window = lines[index..lines.len().min(index + 4)].join(" ");
        let compact: String = window.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.contains("publicstaticvoidmain(") || compact.contains("staticpublicvoidmain(") {
            return true;
        }
    }
    false
}

fn strip_block_comments(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut in_string = false;
    let mut in_char = false;
    while index < bytes.len() {
        if !in_string
            && !in_char
            && index + 1 < bytes.len()
            && bytes[index] == b'/'
            && bytes[index + 1] == b'*'
        {
            index += 2;
            while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/') {
                if bytes[index] == b'\n' {
                    result.push('\n');
                }
                index += 1;
            }
            index = (index + 2).min(bytes.len());
            continue;
        }
        let ch = bytes[index] as char;
        if ch == '"' && !in_char {
            in_string = !in_string;
        } else if ch == '\'' && !in_string {
            in_char = !in_char;
        } else if ch == '\\' && (in_string || in_char) {
            result.push(ch);
            index += 1;
            if index < bytes.len() {
                result.push(bytes[index] as char);
            }
            index += 1;
            continue;
        }
        result.push(ch);
        index += 1;
    }
    result
}
