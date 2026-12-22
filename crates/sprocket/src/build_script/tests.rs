use std::fs;

use tempfile::tempdir;

use crate::build::Project;
use crate::manifest::Manifest;
use crate::ui::{ColorChoice, Ui};

use super::engine::{BuildScriptEngine, BuildScriptRequest};
use super::rhai_engine::RhaiBuildScriptEngine;
use super::run_build_script;

fn test_ui() -> Ui {
    Ui::new(true, 0, ColorChoice::Never)
}

#[test]
fn rhai_engine_collects_outputs_and_host_helpers() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let out_dir = root.join("out");
    let cache_dir = root.join("cache");
    fs::create_dir_all(&out_dir).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();
    fs::write(root.join("input.json"), r#"{"name":"demo","count":2}"#).unwrap();
    let script_path = root.join("build.rhai");
    fs::write(
        &script_path,
        r#"
let data = parse_json(read_file("input.json"));
write_file("generated/Gen.java", "class Gen {}");
create_dir("resources");
write_file("resources/info.txt", replace_all("hello ${name}", "${name}", data["name"]));
add_source_dir("generated");
add_resource_dir("resources");
add_classpath("input.json");
embed_jar("input.json");
set_manifest_attribute("X-Test", "yes");
rerun_if_changed("input.json");
if data["count"] != 2 { throw "unexpected count"; }
if !offline() { throw "expected offline"; }
if profile() != "debug" { throw "unexpected profile"; }
"#,
    )
    .unwrap();

    let request = BuildScriptRequest {
        script_path: &script_path,
        project_root: root,
        out_dir: &out_dir,
        cache_dir: &cache_dir,
        package_name: "demo",
        package_version: "0.1.0",
        profile: "debug",
        features: &[],
        offline: true,
        ui: test_ui(),
    };
    let output = RhaiBuildScriptEngine.run(&request).unwrap();
    assert_eq!(
        output.source_dirs,
        vec![std::path::PathBuf::from("generated")]
    );
    assert_eq!(
        output.resource_dirs,
        vec![std::path::PathBuf::from("resources")]
    );
    assert_eq!(
        output.classpath,
        vec![std::path::PathBuf::from("input.json")]
    );
    assert_eq!(
        output.embed_jars,
        vec![std::path::PathBuf::from("input.json")]
    );
    assert_eq!(
        output.manifest.get("X-Test").map(String::as_str),
        Some("yes")
    );
    assert_eq!(
        output.rerun_if_changed,
        vec![std::path::PathBuf::from("input.json")]
    );
    assert_eq!(
        fs::read_to_string(root.join("resources/info.txt")).unwrap(),
        "hello demo"
    );
}

#[test]
fn run_build_script_caches_outputs_and_reruns_when_input_changes() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("src/main/java")).unwrap();
    fs::write(root.join("input.txt"), "one").unwrap();
    fs::write(
        root.join("build.rhai"),
        r#"
rerun_if_changed("input.txt");
let generated = out_dir() + "/generated";
create_dir(generated);
write_file(generated + "/Gen.java", "class Gen {}");
add_source_dir(generated);
"#,
    )
    .unwrap();
    let manifest: Manifest = toml::from_str(
        r#"
[package]
name = "demo"
version = "0.1.0"

[build]
script = "build.rhai"
"#,
    )
    .unwrap();
    let project = Project::new_member(
        root.to_path_buf(),
        root.join("Sprocket.toml"),
        manifest,
        root.join("target"),
        false,
    );

    let first = run_build_script(&project, &[], false, true, test_ui())
        .unwrap()
        .expect("script should run");
    let second = run_build_script(&project, &[], false, true, test_ui())
        .unwrap()
        .expect("cached script result should be reused");
    assert_eq!(first.fingerprint, second.fingerprint);
    assert_eq!(first.output.source_dirs.len(), 1);
    assert!(
        root.join("target/debug/build-script/out/generated/Gen.java")
            .is_file()
    );

    fs::write(root.join("input.txt"), "two").unwrap();
    let third = run_build_script(&project, &[], false, true, test_ui())
        .unwrap()
        .unwrap();
    assert_ne!(first.fingerprint, third.fingerprint);

    let with_feature = run_build_script(&project, &["extra".to_owned()], false, true, test_ui())
        .unwrap()
        .unwrap();
    assert_ne!(third.fingerprint, with_feature.fingerprint);
}

#[test]
fn rhai_engine_exposes_enabled_features() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let out_dir = root.join("out");
    let cache_dir = root.join("cache");
    fs::create_dir_all(&out_dir).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();
    let script_path = root.join("build.rhai");
    fs::write(
        &script_path,
        r#"
if !has_feature("fast") { throw "missing fast feature"; }
if !feature_enabled("extra") { throw "missing extra feature"; }
if !is_feature_enabled("fast") { throw "missing fast alias"; }
if has_feature("missing") { throw "unexpected missing feature"; }
if features().len() != 2 { throw "unexpected feature count"; }
if enabled_features().len() != 2 { throw "unexpected enabled feature count"; }
"#,
    )
    .unwrap();
    let features = vec!["extra".to_owned(), "fast".to_owned()];
    let request = BuildScriptRequest {
        script_path: &script_path,
        project_root: root,
        out_dir: &out_dir,
        cache_dir: &cache_dir,
        package_name: "demo",
        package_version: "0.1.0",
        profile: "debug",
        features: &features,
        offline: true,
        ui: test_ui(),
    };
    RhaiBuildScriptEngine.run(&request).unwrap();
}
