use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sprocket_javac::{CompileOptions, compile_source};

/// Byte-for-byte parity is pinned to OpenJDK 21+ class-file layout. JDK 17
const MIN_PARITY_JDK: u32 = 21;

fn jdk_binary(directory: &Path, name: &str) -> PathBuf {
    directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

pub(crate) fn find_javac() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SPROCKET_JAVAC") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(path) = std::env::var_os("JAVA_HOME") {
        let candidate = jdk_binary(&Path::new(&path).join("bin"), "javac");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let root = Path::new(&home).join(".sprocket").join("jdk");
        if let Ok(default) = fs::read_to_string(root.join("default")) {
            let candidate = jdk_binary(&root.join(default.trim()).join("bin"), "javac");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let candidate = jdk_binary(&entry.path().join("bin"), "javac");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let output = Command::new("javac").arg("-version").output().ok()?;
    if output.status.success() {
        Some(PathBuf::from("javac"))
    } else {
        None
    }
}

pub(crate) fn javac_release(javac: &Path) -> u32 {
    let output = Command::new(javac)
        .arg("-version")
        .output()
        .expect("failed to run javac -version");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = text
        .split_whitespace()
        .nth(1)
        .expect("unexpected javac -version output");
    let version = version.strip_prefix("1.").unwrap_or(version);
    version
        .split('.')
        .next()
        .and_then(|part| part.parse().ok())
        .expect("failed to parse javac release")
}

pub(crate) fn host_options(debug_info: bool, parameters: bool) -> CompileOptions {
    let release = find_javac().map(|javac| javac_release(&javac));
    CompileOptions {
        release,
        debug_info,
        parameters,
    }
}

pub(crate) fn skip_if_release_unsupported(release: u32) -> bool {
    let Some(javac) = find_javac() else {
        eprintln!("skipping release {release} parity test: javac not found");
        return true;
    };
    let host_release = javac_release(&javac);
    if host_release < release {
        eprintln!(
            "skipping release {release} parity test: javac {host_release} does not support it"
        );
        return true;
    }
    false
}

pub(crate) fn javap_path(javac: &Path) -> Option<PathBuf> {
    let javap = format!("javap{}", std::env::consts::EXE_SUFFIX);
    let candidate = if javac.is_absolute() {
        javac.with_file_name(javap)
    } else {
        PathBuf::from(javap)
    };
    candidate.is_file().then_some(candidate)
}

pub(crate) fn compare(name: &str, source: &str, options: &CompileOptions, javac_args: &[&str]) {
    let Some(javac) = find_javac() else {
        eprintln!("skipping {name}: javac not found");
        return;
    };
    let host_release = javac_release(&javac);
    if host_release < MIN_PARITY_JDK {
        eprintln!(
            "skipping {name}: JDK {MIN_PARITY_JDK}+ required for byte parity (found {host_release})"
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join(format!("{name}.java"));
    fs::write(&source_path, source).unwrap();
    let out_dir = temp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let mut command = Command::new(&javac);
    command.arg("-d").arg(&out_dir);
    for arg in javac_args {
        command.arg(arg);
    }
    command.arg(&source_path);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "javac failed for {name}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let result = compile_source(&format!("{name}.java"), source, options);
    assert!(
        result.ok(),
        "our compiler failed for {name}: {:?}",
        result.diagnostics
    );
    assert_eq!(result.classes.len(), 1, "expected one class for {name}");
    let our = &result.classes[0];
    let expected_path = out_dir.join(our.path());
    let expected = fs::read(&expected_path)
        .unwrap_or_else(|error| panic!("missing javac class {}: {error}", expected_path.display()));
    if our.bytes != expected {
        eprintln!(
            "MISMATCH {name}: ours {} bytes, javac {} bytes",
            our.bytes.len(),
            expected.len()
        );
        let limit = our.bytes.len().min(expected.len());
        let mut first = None;
        for index in 0..limit {
            if our.bytes[index] != expected[index] {
                first = Some(index);
                break;
            }
        }
        eprintln!("first diff: {:?}", first);
        if let Some(index) = first {
            let start = index.saturating_sub(8);
            let end_ours = (index + 24).min(our.bytes.len());
            let end_expected = (index + 24).min(expected.len());
            eprintln!("ours: {:02x?}", &our.bytes[start..end_ours]);
            eprintln!("java: {:02x?}", &expected[start..end_expected]);
        }
        let ours_path = temp.path().join("ours.class");
        let expected_copy = temp.path().join("expected.class");
        fs::write(&ours_path, &our.bytes).unwrap();
        fs::write(&expected_copy, &expected).unwrap();
        if let Some(javap) = javap_path(&javac) {
            for (label, path) in [("OURS", &ours_path), ("JAVAC", &expected_copy)] {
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
        panic!("class file mismatch for {name}");
    }
}

pub(crate) fn debug_options() -> CompileOptions {
    host_options(true, true)
}
