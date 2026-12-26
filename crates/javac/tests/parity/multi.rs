use std::fs;
use std::path::Path;
use std::process::Command;

use sprocket_javac::{CompileOptions, Source, compile};

use crate::helpers::{debug_options, find_javac, javap_path};

fn compare_multi(files: &[(&str, &str)], options: &CompileOptions, javac_args: &[&str]) {
    let Some(javac) = find_javac() else {
        eprintln!("skipping multi: javac not found");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let out_dir = temp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let mut command = Command::new(&javac);
    command.arg("-d").arg(&out_dir);
    for arg in javac_args {
        command.arg(arg);
    }
    let mut sources = Vec::new();
    for (name, source) in files {
        let path = temp.path().join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, source).unwrap();
        command.arg(&path);
        sources.push(Source::new(*name, *source));
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "javac failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let result = compile(&sources, options);
    assert!(result.ok(), "our compiler failed: {:?}", result.diagnostics);
    assert!(!result.classes.is_empty());
    for class in &result.classes {
        let expected_path = out_dir.join(class.path());
        let expected = fs::read(&expected_path).unwrap_or_else(|error| {
            panic!("missing javac class {}: {error}", expected_path.display())
        });
        if class.bytes != expected {
            let limit = class.bytes.len().min(expected.len());
            let first = (0..limit).find(|&i| class.bytes[i] != expected[i]);
            eprintln!(
                "MISMATCH {}: ours {} javac {} first {:?}",
                class.internal_name,
                class.bytes.len(),
                expected.len(),
                first
            );
            if let Some(index) = first {
                let start = index.saturating_sub(8);
                eprintln!(
                    "ours: {:02x?}",
                    &class.bytes[start..(index + 24).min(class.bytes.len())]
                );
                eprintln!(
                    "java: {:02x?}",
                    &expected[start..(index + 24).min(expected.len())]
                );
            }
            let ours_path = temp.path().join("ours.class");
            let expected_path2 = temp.path().join("expected.class");
            fs::write(&ours_path, &class.bytes).unwrap();
            fs::write(&expected_path2, &expected).unwrap();
            if let Some(javap) = javap_path(&javac) {
                for (label, path) in [("OURS", &ours_path), ("JAVAC", &expected_path2)] {
                    let output = Command::new(&javap)
                        .args(["-v", "-p"])
                        .arg(path)
                        .output()
                        .unwrap();
                    eprintln!(
                        "==== {label} javap ====\n{}",
                        String::from_utf8_lossy(&output.stdout)
                    );
                }
            }
            panic!("class file mismatch for {}", class.internal_name);
        }
    }
    let expected_count = walkdir_count(&out_dir);
    assert_eq!(result.classes.len(), expected_count);
}

fn walkdir_count(dir: &Path) -> usize {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                stack.push(entry.unwrap().path());
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("class") {
            count += 1;
        }
    }
    count
}

const BASE: &str = r#"package animals;

public class Base {
    protected int base;
    public Base() {
        this.base = 1;
    }
    public Base(int v) {
        this.base = v;
    }
    public int get() {
        return base;
    }
}
"#;

const DERIVED: &str = r#"package animals;

public class Derived extends Base {
    public Derived() {
        super(2);
    }
    public Derived(int v) {
        super(v);
    }
    public int twice() {
        return get() * 2;
    }
    public int baseValue() {
        return super.get() + base;
    }
    public static void main(String[] args) {
        Derived d = new Derived();
        System.out.println(d.twice());
    }
}
"#;

#[test]
fn derived_parity_debug() {
    compare_multi(
        &[("Base.java", BASE), ("Derived.java", DERIVED)],
        &debug_options(),
        &["-g", "-parameters"],
    );
}
