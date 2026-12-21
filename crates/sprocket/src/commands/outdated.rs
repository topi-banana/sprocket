use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};
use serde::Serialize;

use crate::lockfile::Lockfile;
use crate::manifest::NormalizedDependency;
use crate::repository::RepositoryClient;
use crate::version::{compare_versions, is_dynamic_requirement, select_version, version_matches};
use crate::workspace::Workspace;

use super::Context;
use super::args::{OutdatedArgs, OutdatedFormat};

#[derive(Debug, Clone)]
struct DependencyDeclaration {
    member: String,
    manifest: PathBuf,
    section: &'static str,
    group: String,
    artifact: String,
    requirement: String,
    ga: String,
}

#[derive(Debug, Serialize)]
struct OutdatedReport {
    version: u32,
    outdated: usize,
    dependencies: Vec<OutdatedDependency>,
}

#[derive(Debug, Serialize)]
struct OutdatedDependency {
    name: String,
    member: String,
    manifest: String,
    section: &'static str,
    requirement: String,
    current: String,
    latest: String,
    latest_compatible: Option<String>,
    update_available: bool,
    compatible_update_available: bool,
}

pub(super) fn run(context: Context<'_>, args: &OutdatedArgs) -> Result<i32> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let selected = workspace.select_members(&args.selection.package, args.selection.workspace)?;
    let lockfile = Lockfile::load(&workspace.lock_path)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), context.offline, context.ui);
    let report = check_outdated(&workspace, &selected, &client, lockfile.as_ref())?;
    let mut stdout = std::io::stdout().lock();
    match args.format {
        OutdatedFormat::Json => {
            serde_json::to_writer_pretty(&mut stdout, &report)?;
            writeln!(stdout)?;
        }
        OutdatedFormat::Table => print_table(&mut stdout, &report)?,
    }
    Ok(i32::from(args.exit_code && report.outdated > 0))
}

fn check_outdated(
    workspace: &Workspace,
    selected: &[usize],
    client: &RepositoryClient,
    lockfile: Option<&Lockfile>,
) -> Result<OutdatedReport> {
    let declarations = collect_dependencies(workspace, selected)?;
    let mut versions = BTreeMap::new();
    for declaration in &declarations {
        if versions.contains_key(&declaration.ga) {
            continue;
        }
        let available = client
            .fetch_metadata_versions(&declaration.group, &declaration.artifact)
            .with_context(|| {
                format!(
                    "failed to fetch available versions for `{}`",
                    declaration.ga
                )
            })?;
        versions.insert(declaration.ga.clone(), available);
    }
    analyze_declarations(&workspace.root, &declarations, lockfile, &versions)
}

fn collect_dependencies(
    workspace: &Workspace,
    selected: &[usize],
) -> Result<Vec<DependencyDeclaration>> {
    let mut declarations = Vec::new();
    for &index in selected {
        let member = &workspace.members[index];
        let sections: [(&'static str, Vec<NormalizedDependency>); 4] = [
            ("dependencies", member.manifest.main_dependencies()?),
            ("dev-dependencies", member.manifest.dev_dependencies()?),
            ("build-dependencies", member.manifest.build_dependencies()?),
            (
                "annotation-processors",
                member.manifest.annotation_processors()?,
            ),
        ];
        for (section, dependencies) in sections {
            for dependency in dependencies {
                if dependency.path.is_some() {
                    continue;
                }
                let Some(requirement) = dependency.version else {
                    continue;
                };
                let ga = format!("{}:{}", dependency.group, dependency.artifact);
                declarations.push(DependencyDeclaration {
                    member: member.manifest.package.name.clone(),
                    manifest: member.manifest_path.clone(),
                    section,
                    group: dependency.group,
                    artifact: dependency.artifact,
                    requirement,
                    ga,
                });
            }
        }
    }
    Ok(declarations)
}

fn analyze_declarations(
    workspace_root: &Path,
    declarations: &[DependencyDeclaration],
    lockfile: Option<&Lockfile>,
    versions: &BTreeMap<String, Vec<String>>,
) -> Result<OutdatedReport> {
    let mut dependencies = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let available = versions.get(&declaration.ga).ok_or_else(|| {
            anyhow!(
                "missing version metadata for dependency `{}`",
                declaration.ga
            )
        })?;
        let latest_compatible = select_version(&declaration.requirement, available);
        let latest = select_version("latest.release", available)
            .or_else(|| select_version("latest.integration", available))
            .ok_or_else(|| {
                anyhow!(
                    "maven-metadata.xml for `{}` contains no selectable versions",
                    declaration.ga
                )
            })?;
        let dynamic = is_dynamic_requirement(&declaration.requirement);
        let current = if dynamic {
            match lockfile.and_then(|lock| lock.find(&declaration.ga)) {
                Some(locked) if version_matches(&declaration.requirement, &locked.version) => {
                    locked.version.clone()
                }
                _ => latest_compatible
                    .clone()
                    .unwrap_or_else(|| declaration.requirement.clone()),
            }
        } else {
            declaration.requirement.clone()
        };
        let update_available = compare_versions(&latest, &current) == Ordering::Greater;
        let compatible_update_available = latest_compatible
            .as_deref()
            .is_some_and(|compatible| compare_versions(compatible, &current) == Ordering::Greater);
        let manifest = declaration
            .manifest
            .strip_prefix(workspace_root)
            .unwrap_or(&declaration.manifest)
            .to_string_lossy()
            .replace('\\', "/");
        dependencies.push(OutdatedDependency {
            name: declaration.ga.clone(),
            member: declaration.member.clone(),
            manifest,
            section: declaration.section,
            requirement: declaration.requirement.clone(),
            current,
            latest,
            latest_compatible,
            update_available,
            compatible_update_available,
        });
    }
    let outdated = dependencies
        .iter()
        .filter(|dependency| dependency.update_available)
        .count();
    Ok(OutdatedReport {
        version: 1,
        outdated,
        dependencies,
    })
}

fn print_table(writer: &mut impl Write, report: &OutdatedReport) -> Result<()> {
    if report.dependencies.is_empty() {
        writeln!(writer, "No dependencies found")?;
        return Ok(());
    }
    let mut widths = [
        "Dependency".len(),
        "Current".len(),
        "Latest".len(),
        "Requirement".len(),
        "Manifest".len(),
    ];
    for dependency in &report.dependencies {
        widths[0] = widths[0].max(dependency.name.len());
        widths[1] = widths[1].max(dependency.current.len());
        widths[2] = widths[2].max(dependency.latest.len());
        widths[3] = widths[3].max(dependency.requirement.len());
        widths[4] = widths[4].max(dependency.manifest.len());
    }
    write_row(
        writer,
        ["Dependency", "Current", "Latest", "Requirement", "Manifest"],
        widths,
    )?;
    let dashes: [String; 5] = widths.map(|width| "-".repeat(width));
    write_row(writer, dashes.each_ref().map(String::as_str), widths)?;
    for dependency in &report.dependencies {
        write_row(
            writer,
            [
                dependency.name.as_str(),
                dependency.current.as_str(),
                dependency.latest.as_str(),
                dependency.requirement.as_str(),
                dependency.manifest.as_str(),
            ],
            widths,
        )?;
    }
    Ok(())
}

fn write_row(writer: &mut impl Write, columns: [&str; 5], widths: [usize; 5]) -> Result<()> {
    writeln!(
        writer,
        "{:<width0$}  {:<width1$}  {:<width2$}  {:<width3$}  {:<width4$}",
        columns[0],
        columns[1],
        columns[2],
        columns[3],
        columns[4],
        width0 = widths[0],
        width1 = widths[1],
        width2 = widths[2],
        width3 = widths[3],
        width4 = widths[4],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration(name: &str, manifest: &str, requirement: &str) -> DependencyDeclaration {
        let (group, artifact) = name.split_once(':').unwrap();
        DependencyDeclaration {
            member: "demo".to_owned(),
            manifest: PathBuf::from(manifest),
            section: "dependencies",
            group: group.to_owned(),
            artifact: artifact.to_owned(),
            requirement: requirement.to_owned(),
            ga: name.to_owned(),
        }
    }

    #[test]
    fn reports_newer_release_and_compatible_versions() {
        let declarations = vec![
            declaration("com.example:lib", "app/Sprocket.toml", "1.0.0"),
            declaration("com.example:dynamic", "app/Sprocket.toml", "2.+"),
            declaration("com.example:current", "app/Sprocket.toml", "3.0.0"),
        ];
        let mut versions = BTreeMap::new();
        versions.insert(
            "com.example:lib".to_owned(),
            vec!["1.0.0".to_owned(), "1.2.0".to_owned(), "2.0.0".to_owned()],
        );
        versions.insert(
            "com.example:dynamic".to_owned(),
            vec!["2.1.0".to_owned(), "3.0.0".to_owned()],
        );
        versions.insert("com.example:current".to_owned(), vec!["3.0.0".to_owned()]);
        let report =
            analyze_declarations(Path::new("/workspace"), &declarations, None, &versions).unwrap();
        assert_eq!(report.outdated, 2);
        let lib = &report.dependencies[0];
        assert_eq!(lib.current, "1.0.0");
        assert_eq!(lib.latest, "2.0.0");
        assert_eq!(lib.latest_compatible.as_deref(), Some("1.0.0"));
        assert!(lib.update_available);
        assert!(!lib.compatible_update_available);
        assert_eq!(lib.manifest, "app/Sprocket.toml");
        let dynamic = &report.dependencies[1];
        assert_eq!(dynamic.current, "2.1.0");
        assert_eq!(dynamic.latest, "3.0.0");
        assert_eq!(dynamic.latest_compatible.as_deref(), Some("2.1.0"));
        assert!(dynamic.update_available);
        assert!(!dynamic.compatible_update_available);
        let current = &report.dependencies[2];
        assert!(!current.update_available);
    }

    #[test]
    fn uses_locked_version_for_dynamic_requirements() {
        let declarations = vec![declaration("com.example:dynamic", "Sprocket.toml", "2.+")];
        let mut versions = BTreeMap::new();
        versions.insert(
            "com.example:dynamic".to_owned(),
            vec!["2.0.0".to_owned(), "2.1.0".to_owned()],
        );
        let lock = Lockfile {
            version: crate::lockfile::LOCKFILE_VERSION,
            packages: vec![crate::lockfile::LockedPackage {
                name: "com.example:dynamic".to_owned(),
                version: "2.0.0".to_owned(),
                source: Some("registry+https://repo1.maven.org/maven2".to_owned()),
                checksum: None,
                dependencies: Vec::new(),
            }],
        };
        let report = analyze_declarations(
            Path::new("/workspace"),
            &declarations,
            Some(&lock),
            &versions,
        )
        .unwrap();
        assert_eq!(report.dependencies[0].current, "2.0.0");
        assert_eq!(
            report.dependencies[0].latest_compatible.as_deref(),
            Some("2.1.0")
        );
        assert!(report.dependencies[0].compatible_update_available);
    }

    #[test]
    fn collects_direct_dependencies_from_workspace_members() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(
            root.join("Sprocket.toml"),
            r#"
[workspace]
members = ["app"]
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("app/Sprocket.toml"),
            r#"
[package]
name = "app"
version = "0.1.0"
edition = "21"

[dependencies]
gson = "2.11.0"
local = { path = "../local" }

[dev-dependencies]
junit = "4.13.2"

[build-dependencies]
lombok = "1.18.48"
"#,
        )
        .unwrap();
        let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
        let declarations = collect_dependencies(&workspace, &[0]).unwrap();
        let names: Vec<&str> = declarations.iter().map(|dep| dep.ga.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "com.google.code.gson:gson",
                "junit:junit",
                "org.projectlombok:lombok"
            ]
        );
        assert!(declarations.iter().all(|dep| dep.member == "app"));
        assert!(
            declarations
                .iter()
                .all(|dep| dep.manifest == root.join("app/Sprocket.toml"))
        );
    }

    #[test]
    fn checks_versions_from_configured_repository() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let repository = root.join("repo");
        let metadata_dir = repository.join("com/example/lib");
        std::fs::create_dir_all(&metadata_dir).unwrap();
        std::fs::write(
            metadata_dir.join("maven-metadata.xml"),
            r"<metadata>
  <groupId>com.example</groupId>
  <artifactId>lib</artifactId>
  <versioning>
    <versions>
      <version>1.0.0</version>
      <version>1.2.0</version>
      <version>2.0.0</version>
    </versions>
  </versioning>
</metadata>",
        )
        .unwrap();
        let repository_url = format!(
            "file://{}",
            repository.display().to_string().replace('\\', "/")
        );
        std::fs::write(
            root.join("Sprocket.toml"),
            format!(
                r#"
[package]
name = "demo"
version = "0.1.0"
edition = "21"

[dependencies]
"com.example:lib" = "1.0.0"

[repositories]
central = false
local = "{repository_url}"
"#
            ),
        )
        .unwrap();
        let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
        let client = RepositoryClient::new_for_test(
            root.join("cache"),
            workspace.repositories.clone(),
            crate::ui::Ui::new(true, 0, crate::ui::ColorChoice::Never),
        );
        let report = check_outdated(&workspace, &[0], &client, None).unwrap();
        assert_eq!(report.outdated, 1);
        assert_eq!(report.dependencies[0].current, "1.0.0");
        assert_eq!(report.dependencies[0].latest, "2.0.0");
        assert_eq!(report.dependencies[0].manifest, "Sprocket.toml");
    }
}
