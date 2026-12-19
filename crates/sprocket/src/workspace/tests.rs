use std::path::Path;

use super::Workspace;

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

    let from_child = Workspace::discover(Some(&root.join("child/Sprocket.toml")), None).unwrap();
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
