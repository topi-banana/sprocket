use std::fs;
use std::process::Command;

const fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_sprocket-javac")
}

#[test]
fn cli_compiles_source_files() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Hello.java");
    fs::write(
        &source,
        "public class Hello {\n    public static int add(int a, int b) {\n        return a + b;\n    }\n}\n",
    )
    .unwrap();
    let output_dir = temp.path().join("classes");
    let output = Command::new(binary())
        .arg("-d")
        .arg(&output_dir)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output_dir.join("Hello.class").is_file());
}

#[test]
fn cli_reports_compile_errors() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Broken.java");
    fs::write(&source, "public class Broken {\n    void method( {\n}\n").unwrap();
    let output = Command::new(binary())
        .arg("-d")
        .arg(temp.path().join("classes"))
        .arg(&source)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error:"), "stderr: {stderr}");
}

#[test]
fn cli_batch_mode_compiles_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Hello.java");
    fs::write(
        &source,
        "public class Hello { int add(int a, int b) { return a + b; } }\n",
    )
    .unwrap();
    let classes = temp.path().join("classes");
    let manifest = temp.path().join("manifest.tsv");
    fs::write(
        &manifest,
        format!("0\t{}\t{}\n", source.display(), classes.display()),
    )
    .unwrap();
    let output = Command::new(binary())
        .arg("--batch")
        .arg(&manifest)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "OK\t0\n");
    assert!(classes.join("Hello.class").is_file());
}
