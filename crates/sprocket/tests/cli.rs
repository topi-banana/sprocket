use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

const fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_sprocket")
}

fn write_project(root: &std::path::Path, source: &str) {
    fs::create_dir_all(root.join("src/main/java/hello")).unwrap();
    fs::write(
        root.join("Sprocket.toml"),
        "[package]\nname = \"hello\"\nversion = \"0.1.0\"\nedition = \"27\"\nmain-class = \"hello.Main\"\n\n[dependencies]\n",
    )
    .unwrap();
    fs::write(root.join("src/main/java/hello/Main.java"), source).unwrap();
}

#[test]
fn build_uses_builtin_javac_without_native_compiler() {
    let temp = tempfile::tempdir().unwrap();
    write_project(
        temp.path(),
        "package hello;\npublic class Main {\n    public static void main(String[] args) {\n        System.out.println(\"Hello, world!\");\n    }\n}\n",
    );
    let output = Command::new(binary())
        .arg("build")
        .current_dir(temp.path())
        .env("SPROCKET_JAVAC", "/nonexistent/javac")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let class = temp.path().join("target/debug/classes/hello/Main.class");
    assert!(class.is_file());
    assert!(temp.path().join("target/debug/hello.jar").is_file());
}

#[test]
fn fmt_lint_and_typecheck_commands() {
    let temp = tempfile::tempdir().unwrap();
    let source = "package hello;\npublic class Main {\npublic static void main(String[]args) {\nSystem.out.println(\"Hello, world!\");\n}\n}\n";
    write_project(temp.path(), source);
    let source_path = temp.path().join("src/main/java/hello/Main.java");

    let check = Command::new(binary())
        .args(["fmt", "--check"])
        .arg(&source_path)
        .output()
        .unwrap();
    assert!(!check.status.success());
    let format = Command::new(binary())
        .arg("fmt")
        .arg(&source_path)
        .output()
        .unwrap();
    assert!(format.status.success());
    let check = Command::new(binary())
        .args(["fmt", "--check"])
        .arg(&source_path)
        .output()
        .unwrap();
    assert!(check.status.success());

    let lint = Command::new(binary())
        .arg("lint")
        .arg(&source_path)
        .output()
        .unwrap();
    assert!(lint.status.success());

    let typecheck = Command::new(binary())
        .arg("typecheck")
        .arg(&source_path)
        .output()
        .unwrap();
    assert!(typecheck.status.success());

    fs::write(
        &source_path,
        "package hello;\npublic class Main {\n    int bad() { return \"no\"; }\n}\n",
    )
    .unwrap();
    let typecheck = Command::new(binary())
        .arg("typecheck")
        .arg(&source_path)
        .output()
        .unwrap();
    assert!(!typecheck.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&typecheck.stdout),
        String::from_utf8_lossy(&typecheck.stderr)
    );
    assert!(combined.contains("return") || combined.contains("cannot be converted"));
}

#[test]
fn lint_honors_manifest_lints() {
    let temp = tempfile::tempdir().unwrap();
    let source = "package hello;\npublic class Main {\n    int f(String value) { return value.length(); }\n}\n";
    write_project(temp.path(), source);
    let source_path = temp.path().join("src/main/java/hello/Main.java");
    let manifest_path = temp.path().join("Sprocket.toml");
    let base_manifest = fs::read_to_string(&manifest_path).unwrap();

    let default = Command::new(binary())
        .arg("lint")
        .arg(&source_path)
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(
        default.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&default.stdout),
        String::from_utf8_lossy(&default.stderr)
    );

    fs::write(
        &manifest_path,
        format!("{base_manifest}\n[lints.nullability]\nlevel = \"deny\"\ndefault = \"nullable\"\n"),
    )
    .unwrap();
    let denied = Command::new(binary())
        .arg("lint")
        .arg(&source_path)
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(!denied.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&denied.stdout),
        String::from_utf8_lossy(&denied.stderr)
    );
    assert!(combined.contains("[nullability]"), "{combined}");
    assert!(combined.contains("nullable"), "{combined}");

    fs::write(
        &manifest_path,
        format!("{base_manifest}\n[lints.nullability]\nlevel = \"warn\"\nrule = \"enforce\"\n"),
    )
    .unwrap();
    let warned = Command::new(binary())
        .arg("lint")
        .arg(&source_path)
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(warned.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&warned.stdout),
        String::from_utf8_lossy(&warned.stderr)
    );
    assert!(combined.contains("warning"), "{combined}");
    assert!(combined.contains("missing nullability"), "{combined}");

    fs::write(
        &manifest_path,
        format!("{base_manifest}\n[lints]\nnullability = \"allow\"\n"),
    )
    .unwrap();
    let allowed = Command::new(binary())
        .arg("lint")
        .arg(&source_path)
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(allowed.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&allowed.stdout),
        String::from_utf8_lossy(&allowed.stderr)
    );
    assert!(!combined.contains("[nullability]"), "{combined}");
}

#[test]
fn lint_honors_workspace_lints_and_member_overrides() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir_all(temp.path().join("app/src/main/java/demo")).unwrap();
    fs::write(
        temp.path().join("Sprocket.toml"),
        "[workspace]\nmembers = [\"app\"]\n\n[workspace.lints.nullability]\nlevel = \"deny\"\ndefault = \"nullable\"\n",
    )
    .unwrap();
    let member_manifest = temp.path().join("app/Sprocket.toml");
    fs::write(
        &member_manifest,
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[lints]\nworkspace = true\n",
    )
    .unwrap();
    fs::write(
        temp.path().join("app/src/main/java/demo/Main.java"),
        "package demo; class Main { int f(String value) { return value.length(); } }\n",
    )
    .unwrap();

    let denied = Command::new(binary())
        .arg("lint")
        .current_dir(temp.path().join("app"))
        .output()
        .unwrap();
    assert!(!denied.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&denied.stdout),
        String::from_utf8_lossy(&denied.stderr)
    );
    assert!(combined.contains("[nullability]"), "{combined}");
    assert!(combined.contains("nullable"), "{combined}");

    let mut manifest = fs::read_to_string(&member_manifest).unwrap();
    manifest.push_str("\n[lints.nullability]\nlevel = \"allow\"\n");
    fs::write(&member_manifest, manifest).unwrap();
    let allowed = Command::new(binary())
        .arg("lint")
        .current_dir(temp.path().join("app"))
        .output()
        .unwrap();
    assert!(
        allowed.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&allowed.stdout),
        String::from_utf8_lossy(&allowed.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&allowed.stdout),
        String::from_utf8_lossy(&allowed.stderr)
    );
    assert!(!combined.contains("[nullability]"), "{combined}");
}

#[test]
fn lsp_command_speaks_framed_json_rpc() {
    let mut child = Command::new(binary())
        .args(["lsp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let shutdown = r#"{"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}"#;
    let exit = r#"{"jsonrpc":"2.0","method":"exit"}"#;
    for payload in [init, shutdown, exit] {
        write!(
            stdin,
            "Content-Length: {}\r\n\r\n{}",
            payload.len(),
            payload
        )
        .unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("documentFormattingProvider"));
    assert!(text.contains("Content-Length:"));
}
