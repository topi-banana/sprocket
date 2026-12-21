use std::path::Path;

use super::Manifest;
use super::repositories::CENTRAL_REPOSITORY;

#[test]
fn parses_cargo_style_manifest_and_dependency_forms() {
    let text = r#"
[package]
name = "demo"
version = "0.1.0"
edition = "2021"
main-class = "demo.Main"
authors = ["Ada Lovelace"]

[dependencies]
"com.google.guava:guava" = "33.4.0-jre"
gson = { version = "2.11.0" }
custom = { group = "com.example", artifact = "custom", version = "1.0.0", scope = "runtime", exclude = ["bad:dep", { group = "other", artifact = "*" }], transitive = false, classifier = "linux-x86_64" }

[dev-dependencies]
junit = "4.13.2"

[build-dependencies]
lombok = "1.18.48"

[build]
script = "build.rhai"

[repositories]
local = "file:///tmp/m2"
central = false
"#;
    let manifest: Manifest = toml::from_str(text).expect("manifest should parse");
    manifest.validate().expect("manifest should validate");
    assert_eq!(manifest.package.name, "demo");
    assert_eq!(
        manifest
            .package
            .java_release(&manifest.build)
            .unwrap()
            .as_deref(),
        Some("17")
    );
    let deps = manifest.main_dependencies().unwrap();
    assert_eq!(deps.len(), 3);
    let guava = deps.iter().find(|dep| dep.artifact == "guava").unwrap();
    assert_eq!(guava.group, "com.google.guava");
    assert_eq!(guava.version.as_deref(), Some("33.4.0-jre"));
    let gson = deps.iter().find(|dep| dep.artifact == "gson").unwrap();
    assert_eq!(gson.group, "com.google.code.gson");
    let custom = deps.iter().find(|dep| dep.artifact == "custom").unwrap();
    assert_eq!(custom.group, "com.example");
    assert_eq!(custom.scope.as_deref(), Some("runtime"));
    assert!(!custom.transitive);
    assert_eq!(custom.classifier.as_deref(), Some("linux-x86_64"));
    assert_eq!(custom.exclusions.len(), 2);
    assert!(custom.exclusions[0].matches("bad", "dep"));
    assert!(custom.exclusions[1].matches("other", "anything"));
    assert_eq!(manifest.dev_dependencies().unwrap().len(), 1);
    assert_eq!(manifest.build_dependencies().unwrap().len(), 1);
    assert_eq!(manifest.repository_urls().unwrap(), vec!["file:///tmp/m2"]);
    assert_eq!(
        manifest.build_script_path(Path::new("/tmp/demo")),
        Some(Path::new("/tmp/demo/build.rhai").to_path_buf())
    );
    assert_eq!(
        manifest.main_source_roots(Path::new("/tmp/demo")),
        vec![Path::new("/tmp/demo/src/main/java")]
    );
}

#[test]
fn defaults_to_maven_central_and_maps_rust_edition_years() {
    let text = r#"
[package]
name = "demo"
version = "0.1.0"
edition = "2024"
"#;
    let manifest: Manifest = toml::from_str(text).unwrap();
    assert_eq!(
        manifest
            .package
            .java_release(&manifest.build)
            .unwrap()
            .as_deref(),
        Some("21")
    );
    assert_eq!(
        manifest.repository_urls().unwrap(),
        vec![CENTRAL_REPOSITORY.to_owned()]
    );
    assert!(manifest.main_dependencies().unwrap().is_empty());
}

#[test]
fn rejects_invalid_java_edition() {
    let text = r#"
[package]
name = "demo"
version = "0.1.0"
edition = "latest"
"#;
    let manifest: Manifest = toml::from_str(text).unwrap();
    assert!(manifest.package.java_release(&manifest.build).is_err());
}
