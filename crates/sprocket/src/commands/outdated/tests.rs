use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::repository::RepositoryClient;
use crate::workspace::Workspace;

use super::DependencyDeclaration;
use super::analyze::analyze_declarations;
use super::collect::{check_outdated, collect_dependencies};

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
    let lock = crate::lockfile::Lockfile {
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
