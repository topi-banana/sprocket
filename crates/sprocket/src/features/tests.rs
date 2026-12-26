use std::fs;
use std::path::Path;

use crate::manifest::Manifest;
use crate::workspace::Workspace;

use super::*;

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn builds_effective_feature_map_and_validates_references() {
    let manifest: Manifest = toml::from_str(
        r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
plain = { group = "com.example", artifact = "plain", version = "1.0" }
opt = { group = "com.example", artifact = "opt", version = "1.0", optional = true }
hidden = { group = "com.example", artifact = "hidden", version = "1.0", optional = true }

[features]
default = ["extra"]
extra = ["alias", "dep:hidden"]
alias = ["opt"]
"#,
    )
    .unwrap();
    let features = effective_features(&manifest).unwrap();
    assert_eq!(features["default"], vec!["extra"]);
    assert_eq!(features["extra"], vec!["alias", "dep:hidden"]);
    assert_eq!(features["alias"], vec!["opt"]);
    assert_eq!(features["opt"], vec!["dep:opt"]);
    assert!(!features.contains_key("hidden"));
    assert!(!features.contains_key("plain"));
}

#[test]
fn rejects_invalid_feature_references() {
    let missing: Manifest = toml::from_str(
        r#"
[package]
name = "demo"
version = "0.1.0"

[features]
default = ["nope"]
"#,
    )
    .unwrap();
    let error = effective_features(&missing).unwrap_err().to_string();
    assert!(error.contains("not a feature"), "{error}");

    let non_optional: Manifest = toml::from_str(
        r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
plain = { group = "com.example", artifact = "plain", version = "1.0" }

[features]
default = ["dep:plain"]
"#,
    )
    .unwrap();
    let error = effective_features(&non_optional).unwrap_err().to_string();
    assert!(error.contains("not an optional dependency"), "{error}");
}

#[test]
#[allow(clippy::too_many_lines)]
fn propagates_features_across_workspace_dependencies() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    write_file(
        &root.join("Sprocket.toml"),
        r#"
[workspace]
members = ["app", "lib", "opt"]
"#,
    );
    write_file(
        &root.join("app/Sprocket.toml"),
        r#"
[package]
name = "app"
version = "0.1.0"

[dependencies]
lib = { path = "../lib", default-features = false }
opt = { path = "../opt", optional = true }

[features]
default = ["extra"]
extra = ["lib/b", "dep:opt"]
"#,
    );
    write_file(
        &root.join("lib/Sprocket.toml"),
        r#"
[package]
name = "lib"
version = "0.1.0"

[features]
default = ["a"]
a = []
b = []
"#,
    );
    write_file(
        &root.join("opt/Sprocket.toml"),
        r#"
[package]
name = "opt"
version = "0.1.0"

[features]
default = ["d"]
d = []
"#,
    );
    let workspace = Workspace::discover(Some(&root.join("Sprocket.toml")), None).unwrap();
    let app = workspace.member_index_by_name("app").unwrap();
    let lib = workspace.member_index_by_name("lib").unwrap();
    let opt = workspace.member_index_by_name("opt").unwrap();

    let features = resolve_features(&workspace, &[app], &FeatureOptions::default()).unwrap();
    assert!(features["app"].enabled.contains("default"));
    assert!(features["app"].enabled.contains("extra"));
    assert!(features["app"].optional_dependencies.contains("opt"));
    assert_eq!(features["lib"].names(), vec!["b"]);
    assert_eq!(features["opt"].names(), vec!["d", "default"]);

    let no_default = resolve_features(
        &workspace,
        &[app],
        &FeatureOptions {
            no_default_features: true,
            ..FeatureOptions::default()
        },
    )
    .unwrap();
    assert!(no_default["app"].enabled.is_empty());
    assert!(!no_default["app"].optional_dependencies.contains("opt"));
    assert!(no_default["lib"].enabled.is_empty());
    assert!(no_default["opt"].enabled.is_empty());

    let selection = resolve_features(
        &workspace,
        &[app],
        &FeatureOptions {
            features: vec!["extra".to_owned()],
            no_default_features: true,
            ..FeatureOptions::default()
        },
    )
    .unwrap();
    assert_eq!(selection["app"].names(), vec!["extra"]);
    assert!(selection["app"].optional_dependencies.contains("opt"));
    assert_eq!(selection["lib"].names(), vec!["b"]);

    let targeted = resolve_features(
        &workspace,
        &[app],
        &FeatureOptions {
            features: vec!["lib/a".to_owned()],
            no_default_features: true,
            ..FeatureOptions::default()
        },
    )
    .unwrap();
    assert_eq!(targeted["lib"].names(), vec!["a"]);
    assert!(targeted["app"].enabled.is_empty());

    let all = resolve_features(
        &workspace,
        &[app, lib, opt],
        &FeatureOptions {
            all_features: true,
            ..FeatureOptions::default()
        },
    )
    .unwrap();
    assert!(all["app"].optional_dependencies.contains("opt"));
    assert_eq!(all["lib"].names(), vec!["a", "b", "default"]);
    assert_eq!(all["opt"].names(), vec!["d", "default"]);

    let error = resolve_features(
        &workspace,
        &[app],
        &FeatureOptions {
            features: vec!["missing".to_owned()],
            ..FeatureOptions::default()
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("does not have feature `missing`"), "{error}");
}
