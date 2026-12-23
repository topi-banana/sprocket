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
