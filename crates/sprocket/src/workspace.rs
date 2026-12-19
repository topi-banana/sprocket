use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use walkdir::WalkDir;

use crate::build::Project;
use crate::manifest::{Manifest, WorkspaceDefaults, WorkspaceSection};

#[derive(Debug, Clone)]
pub(crate) struct Workspace {
    pub(crate) root: PathBuf,
    pub(crate) manifest_path: PathBuf,
    pub(crate) target_dir: PathBuf,
    pub(crate) lock_path: PathBuf,
    pub(crate) members: Vec<Project>,
    pub(crate) default_members: Vec<usize>,
    pub(crate) current_member: Option<usize>,
    pub(crate) has_workspace_manifest: bool,
    pub(crate) repositories: Vec<String>,
}

struct RootInfo {
    manifest_path: PathBuf,
    directory: PathBuf,
    table: toml::Table,
    workspace: Option<WorkspaceSection>,
}

impl Workspace {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn discover(
        manifest_path: Option<&Path>,
        target_dir: Option<&Path>,
    ) -> Result<Self> {
        let cwd = std::env::current_dir().context("failed to determine current directory")?;
        let resolved_manifest = match manifest_path {
            Some(path) => {
                let path = if path.is_dir() || path.extension().is_none() {
                    path.join("Sprocket.toml")
                } else {
                    path.to_path_buf()
                };
                if !path.is_file() {
                    bail!("manifest path `{}` does not exist", path.display());
                }
                path.canonicalize().with_context(|| {
                    format!("failed to resolve manifest path `{}`", path.display())
                })?
            }
            None => find_manifest(&cwd)?,
        };

        let nearest_table = read_toml_table(&resolved_manifest)?;
        let nearest_dir = resolved_manifest
            .parent()
            .ok_or_else(|| {
                anyhow!(
                    "manifest `{}` has no parent directory",
                    resolved_manifest.display()
                )
            })?
            .to_path_buf();

        let root = if nearest_table.contains_key("workspace") {
            root_info_from(&resolved_manifest)?
        } else {
            let mut found = None;
            let mut ancestor = nearest_dir.parent();
            while let Some(directory) = ancestor {
                let candidate = directory.join("Sprocket.toml");
                if candidate.is_file() {
                    let table = read_toml_table(&candidate)?;
                    if let Some(workspace_value) = table.get("workspace") {
                        let section: WorkspaceSection =
                            workspace_value.clone().try_into().with_context(|| {
                                format!("failed to parse [workspace] in `{}`", candidate.display())
                            })?;
                        let canonical_candidate = candidate.canonicalize().with_context(|| {
                            format!("failed to resolve manifest `{}`", candidate.display())
                        })?;
                        let canonical_dir = directory
                            .canonicalize()
                            .unwrap_or_else(|_| directory.to_path_buf());
                        let member_dirs = resolve_member_dirs(&canonical_dir, &section)?;
                        let in_members = member_dirs.iter().any(|dir| dir == &nearest_dir);
                        let relative = nearest_dir
                            .strip_prefix(&canonical_dir)
                            .map(|path| path.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_default();
                        let excluded = section.exclude.iter().any(|pattern| {
                            wildcard_match(pattern.trim_end_matches('/'), &relative)
                        });
                        if in_members {
                            found = Some(RootInfo {
                                manifest_path: canonical_candidate,
                                directory: canonical_dir,
                                table,
                                workspace: Some(section),
                            });
                            break;
                        }
                        if excluded {
                            break;
                        }
                        bail!(
                            "package at `{}` is not a member of workspace at `{}`\n\nhelp: add it to `workspace.members` or `workspace.exclude` in `{}`",
                            nearest_dir.display(),
                            canonical_dir.display(),
                            candidate.display()
                        );
                    }
                }
                ancestor = directory.parent();
            }
            match found {
                Some(root) => root,
                None => root_info_from(&resolved_manifest)?,
            }
        };

        let root_is_workspace = root.workspace.is_some();
        let workspace_section = root.workspace.clone();
        let root_has_package = root.table.contains_key("package");
        let defaults = workspace_section.as_ref().map(|section| WorkspaceDefaults {
            package: section.package.clone(),
            dependencies: section.dependencies.clone(),
            repositories: root.table.get("repositories").cloned(),
            root: root.directory.clone(),
        });
        let target_dir = resolve_target_dir(&root.directory, target_dir);
        let lock_path = root.directory.join("Sprocket.lock");

        let mut members: Vec<Project> = Vec::new();
        let mut seen_dirs: HashSet<PathBuf> = HashSet::new();

        if root_has_package {
            let manifest = Manifest::load_with_workspace(&root.manifest_path, defaults.as_ref())?;
            members.push(Project::new_member(
                root.directory.clone(),
                root.manifest_path.clone(),
                manifest,
                target_dir.clone(),
                root_is_workspace,
            ));
            seen_dirs.insert(root.directory.clone());
        }

        if let Some(section) = &workspace_section {
            for member_dir in resolve_member_dirs(&root.directory, section)? {
                if !seen_dirs.insert(member_dir.clone()) {
                    continue;
                }
                let member_manifest = member_dir.join("Sprocket.toml");
                if !member_manifest.is_file() {
                    bail!(
                        "workspace member `{}` does not contain a `Sprocket.toml`",
                        member_dir.display()
                    );
                }
                let member_manifest = member_manifest.canonicalize().with_context(|| {
                    format!("failed to resolve manifest `{}`", member_manifest.display())
                })?;
                let manifest = Manifest::load_with_workspace(&member_manifest, defaults.as_ref())?;
                members.push(Project::new_member(
                    member_dir,
                    member_manifest,
                    manifest,
                    target_dir.clone(),
                    root_is_workspace,
                ));
            }
        } else if !root_has_package {
            bail!(
                "`{}` is missing a [package] section",
                root.manifest_path.display()
            );
        }

        if members.is_empty() {
            bail!(
                "workspace `{}` contains no packages",
                root.manifest_path.display()
            );
        }

        let mut names = HashSet::new();
        for member in &members {
            let name = &member.manifest.package.name;
            if !names.insert(name.clone()) {
                bail!("two workspace members have the same package name `{name}`");
            }
        }

        let default_members = compute_default_members(
            &root.directory,
            workspace_section.as_ref(),
            root_has_package,
            &members,
        )?;

        let current_member = if resolved_manifest == root.manifest_path {
            if root_is_workspace { None } else { Some(0) }
        } else {
            members
                .iter()
                .position(|member| member.manifest_path == resolved_manifest)
        };

        let mut repositories = Vec::new();
        let mut seen_repositories = HashSet::new();
        for member in &members {
            for url in member.manifest.repository_urls()? {
                if seen_repositories.insert(url.clone()) {
                    repositories.push(url);
                }
            }
        }
        if repositories.is_empty() {
            repositories.push(crate::manifest::normalize_url(
                crate::manifest::CENTRAL_REPOSITORY,
            ));
        }
        for member in &mut members {
            member.repositories.clone_from(&repositories);
        }

        Ok(Self {
            root: root.directory,
            manifest_path: root.manifest_path,
            target_dir,
            lock_path,
            members,
            default_members,
            current_member,
            has_workspace_manifest: root_is_workspace,
            repositories,
        })
    }

    pub(crate) fn member_by_name(&self, name: &str) -> Option<&Project> {
        self.members
            .iter()
            .find(|member| member.manifest.package.name == name)
    }

    pub(crate) fn member_index_by_name(&self, name: &str) -> Option<usize> {
        self.members
            .iter()
            .position(|member| member.manifest.package.name == name)
    }

    pub(crate) fn select_members(
        &self,
        packages: &[String],
        workspace_flag: bool,
    ) -> Result<Vec<usize>> {
        if workspace_flag && !packages.is_empty() {
            bail!("`--workspace` cannot be used together with `--package`");
        }
        if !packages.is_empty() {
            let mut selected = Vec::new();
            for package in packages {
                let index = self.member_index_by_name(package).ok_or_else(|| {
                    anyhow!(
                        "package ID specification `{package}` did not match any package in workspace `{}`",
                        self.root.display()
                    )
                })?;
                if !selected.contains(&index) {
                    selected.push(index);
                }
            }
            selected.sort_unstable();
            return Ok(selected);
        }
        if workspace_flag {
            return Ok((0..self.members.len()).collect());
        }
        if let Some(current) = self.current_member {
            return Ok(vec![current]);
        }
        if !self.default_members.is_empty() {
            return Ok(self.default_members.clone());
        }
        Ok((0..self.members.len()).collect())
    }
}

fn root_info_from(manifest_path: &Path) -> Result<RootInfo> {
    let table = read_toml_table(manifest_path)?;
    let workspace = table
        .get("workspace")
        .cloned()
        .map(|value| -> Result<WorkspaceSection> {
            value.try_into().with_context(|| {
                format!(
                    "failed to parse [workspace] in `{}`",
                    manifest_path.display()
                )
            })
        })
        .transpose()?;
    let directory = manifest_path
        .parent()
        .ok_or_else(|| {
            anyhow!(
                "manifest `{}` has no parent directory",
                manifest_path.display()
            )
        })?
        .canonicalize()
        .with_context(|| format!("failed to resolve `{}`", manifest_path.display()))?;
    Ok(RootInfo {
        manifest_path: manifest_path.to_path_buf(),
        directory,
        table,
        workspace,
    })
}

fn read_toml_table(path: &Path) -> Result<toml::Table> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read manifest at `{}`", path.display()))?;
    let value: toml::Value = toml::from_str(&text)
        .with_context(|| format!("failed to parse manifest at `{}`", path.display()))?;
    match value {
        toml::Value::Table(table) => Ok(table),
        _ => bail!("manifest at `{}` must be a TOML table", path.display()),
    }
}

fn resolve_target_dir(root: &Path, cli_target: Option<&Path>) -> PathBuf {
    let configured = cli_target
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("SPROCKET_TARGET_DIR").map(PathBuf::from));
    match configured {
        Some(path) if path.is_absolute() => path,
        Some(path) => root.join(path),
        None => root.join("target"),
    }
}

fn resolve_member_dirs(root: &Path, section: &WorkspaceSection) -> Result<Vec<PathBuf>> {
    let mut directories = Vec::new();
    let mut seen = HashSet::new();
    for pattern in &section.members {
        let matched = expand_member_pattern(root, pattern)?;
        if matched.is_empty() {
            bail!("workspace member pattern `{pattern}` did not match any directories");
        }
        for directory in matched {
            let canonical = directory.canonicalize().with_context(|| {
                format!(
                    "failed to resolve workspace member `{}`",
                    directory.display()
                )
            })?;
            let relative = canonical.strip_prefix(root).map_or_else(
                |_| canonical.to_string_lossy().replace('\\', "/"),
                |path| path.to_string_lossy().replace('\\', "/"),
            );
            let excluded = section
                .exclude
                .iter()
                .any(|exclude| wildcard_match(exclude.trim_end_matches('/'), &relative));
            if excluded {
                continue;
            }
            if seen.insert(canonical.clone()) {
                directories.push(canonical);
            }
        }
    }
    Ok(directories)
}

fn expand_member_pattern(root: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
    let normalized = pattern.trim().replace('\\', "/");
    let normalized = normalized.trim_start_matches("./").trim_end_matches('/');
    if normalized.is_empty() || normalized == "." {
        return Ok(vec![root.to_path_buf()]);
    }
    if !normalized.contains(['*', '?']) {
        let path = root.join(normalized);
        return Ok(if path.is_dir() {
            vec![path]
        } else {
            Vec::new()
        });
    }
    let prefix_segments: Vec<&str> = normalized
        .split('/')
        .take_while(|segment| !segment.contains(['*', '?']))
        .collect();
    let base = prefix_segments
        .iter()
        .fold(root.to_path_buf(), |path, segment| path.join(segment));
    if !base.is_dir() {
        return Ok(Vec::new());
    }
    let mut matches = Vec::new();
    for entry in WalkDir::new(&base)
        .follow_links(false)
        .min_depth(0)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !matches!(name.as_ref(), "target" | ".git" | ".sprocket") || entry.depth() == 0
        })
    {
        let entry = entry
            .with_context(|| format!("failed to walk workspace member pattern `{pattern}`"))?;
        if !entry.file_type().is_dir() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .unwrap_or_else(|_| entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        if wildcard_match(normalized, &relative) {
            matches.push(entry.path().to_path_buf());
        }
    }
    matches.sort();
    Ok(matches)
}

pub(crate) fn matches_member_pattern(pattern: &str, relative: &str) -> bool {
    let pattern = pattern
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    wildcard_match(pattern, relative)
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; text.len() + 1]; pattern.len() + 1];
    dp[0][0] = true;
    for i in 0..pattern.len() {
        if pattern[i] == '*' {
            dp[i + 1][0] = dp[i][0];
        }
    }
    let mut i = 0;
    while i < pattern.len() {
        if pattern[i] == '*' {
            let double = i + 1 < pattern.len() && pattern[i + 1] == '*';
            if double {
                for j in 0..=text.len() {
                    if dp[i][j] {
                        dp[i + 2][j] = true;
                    }
                }
                for j in 1..=text.len() {
                    if dp[i + 2][j - 1] {
                        dp[i + 2][j] = true;
                    }
                }
                i += 2;
                continue;
            }
            for j in 0..=text.len() {
                if dp[i][j] {
                    dp[i + 1][j] = true;
                }
            }
            for j in 1..=text.len() {
                if dp[i + 1][j - 1] && text[j - 1] != '/' {
                    dp[i + 1][j] = true;
                }
            }
        } else if pattern[i] == '?' {
            for j in 1..=text.len() {
                if dp[i][j - 1] && text[j - 1] != '/' {
                    dp[i + 1][j] = true;
                }
            }
        } else {
            for j in 1..=text.len() {
                if dp[i][j - 1] && text[j - 1] == pattern[i] {
                    dp[i + 1][j] = true;
                }
            }
        }
        i += 1;
    }
    dp[pattern.len()][text.len()]
}

fn compute_default_members(
    root: &Path,
    section: Option<&WorkspaceSection>,
    root_has_package: bool,
    members: &[Project],
) -> Result<Vec<usize>> {
    if let Some(section) = section
        && !section.default_members.is_empty()
    {
        let mut selected = Vec::new();
        for pattern in &section.default_members {
            let mut matched = false;
            if let Some(index) = members
                .iter()
                .position(|member| member.manifest.package.name == pattern.trim())
            {
                selected.push(index);
                matched = true;
            } else {
                for directory in expand_member_pattern(root, pattern)? {
                    if let Ok(canonical) = directory.canonicalize()
                        && let Some(index) =
                            members.iter().position(|member| member.root == canonical)
                    {
                        selected.push(index);
                        matched = true;
                    }
                }
            }
            if !matched {
                bail!("default-members pattern `{pattern}` did not match any workspace member");
            }
        }
        selected.sort_unstable();
        selected.dedup();
        return Ok(selected);
    }
    if root_has_package {
        if let Some(index) = members.iter().position(|member| member.root == root) {
            return Ok(vec![index]);
        }
    }
    Ok((0..members.len()).collect())
}

fn find_manifest(cwd: &Path) -> Result<PathBuf> {
    let mut directory = cwd;
    loop {
        let candidate = directory.join("Sprocket.toml");
        if candidate.is_file() {
            return candidate
                .canonicalize()
                .with_context(|| format!("failed to resolve manifest `{}`", candidate.display()));
        }
        match directory.parent() {
            Some(parent) => directory = parent,
            None => {
                bail!(
                    "could not find `Sprocket.toml` in `{}` or any parent directory",
                    cwd.display()
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn discovers_virtual_workspace_with_inheritance_and_glob_members() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        write_file(
            &root.join("Sprocket.toml"),
            r#"
[workspace]
members = ["modules/*"]

[workspace.package]
version = "1.2.3"
edition = "21"

[workspace.dependencies]
gson = "2.11.0"
"#,
        );
        write_file(
            &root.join("modules/a/Sprocket.toml"),
            r#"
[package]
name = "a"
version.workspace = true
edition.workspace = true

[dependencies]
gson = { workspace = true }
"#,
        );
        write_file(
            &root.join("modules/b/Sprocket.toml"),
            r#"
[package]
name = "b"
version.workspace = true
edition.workspace = true
"#,
        );
        write_file(
            &root.join("modules/a/src/main/java/a/A.java"),
            "package a; class A {}",
        );

        let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
        assert!(workspace.has_workspace_manifest);
        assert_eq!(workspace.members.len(), 2);
        assert_eq!(workspace.target_dir, root.join("target"));
        assert_eq!(workspace.lock_path, root.join("Sprocket.lock"));
        assert_eq!(workspace.default_members, vec![0, 1]);
        assert!(workspace.current_member.is_none());
        let member_a = workspace.member_by_name("a").unwrap();
        assert_eq!(member_a.manifest.package.version, "1.2.3");
        assert_eq!(member_a.manifest.package.edition.as_deref(), Some("21"));
        assert!(member_a.namespaced);
        let dependency = &member_a.manifest.main_dependencies().unwrap()[0];
        assert_eq!(dependency.group, "com.google.code.gson");
        assert_eq!(dependency.artifact, "gson");
        assert_eq!(dependency.version.as_deref(), Some("2.11.0"));
        let member_b = workspace.member_by_name("b").unwrap();
        assert_eq!(member_b.manifest.package.version, "1.2.3");
    }

    #[test]
    fn root_package_and_workspace_defaults_to_root_package() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        write_file(
            &root.join("Sprocket.toml"),
            r#"
[package]
name = "rootpkg"
version = "0.1.0"
edition = "21"

[workspace]
members = ["child"]
"#,
        );
        write_file(
            &root.join("child/Sprocket.toml"),
            r#"
[package]
name = "child"
version = "0.2.0"
edition = "21"
"#,
        );
        let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
        assert_eq!(workspace.members.len(), 2);
        assert_eq!(workspace.members[0].manifest.package.name, "rootpkg");
        assert_eq!(workspace.default_members, vec![0]);
        assert!(workspace.current_member.is_none());

        let from_child =
            Workspace::discover(Some(&root.join("child/Sprocket.toml")), None).unwrap();
        assert_eq!(from_child.current_member, Some(1));
        assert_eq!(from_child.root, root);
        assert_eq!(from_child.lock_path, root.join("Sprocket.lock"));

        let selected = from_child.select_members(&[], false).unwrap();
        assert_eq!(selected, vec![1]);
        let all = from_child.select_members(&[], true).unwrap();
        assert_eq!(all, vec![0, 1]);
        let by_name = from_child
            .select_members(&["rootpkg".to_owned()], false)
            .unwrap();
        assert_eq!(by_name, vec![0]);
    }

    #[test]
    fn standalone_package_is_not_namespaced() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        write_file(
            &root.join("Sprocket.toml"),
            r#"
[package]
name = "solo"
version = "0.1.0"
edition = "21"
"#,
        );
        let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
        assert!(!workspace.has_workspace_manifest);
        assert_eq!(workspace.members.len(), 1);
        assert_eq!(workspace.current_member, Some(0));
        assert_eq!(workspace.default_members, vec![0]);
        assert!(!workspace.members[0].namespaced);
        assert_eq!(
            workspace.members[0].work_dir(false),
            root.join("target/debug")
        );
    }
}
