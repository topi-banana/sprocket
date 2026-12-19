use std::path::Path;
use std::process::{Command, Stdio};

pub(super) fn detect_java_edition() -> String {
    let javac = crate::build::jdk_tool("javac", "SPROCKET_JAVAC");
    let output = Command::new(&javac)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let Ok(output) = output else {
        return "17".to_owned();
    };
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for token in combined.split_whitespace() {
        let candidate = token.trim_start_matches("javac").trim();
        if candidate.is_empty() {
            continue;
        }
        let first = candidate.split(['.', '-', '_']).next().unwrap_or("");
        if let Ok(major) = first.parse::<u32>() {
            if major == 1 {
                if let Some(rest) = candidate.strip_prefix("1.") {
                    let minor = rest.split(['.', '-', '_']).next().unwrap_or("");
                    if let Ok(minor) = minor.parse::<u32>() {
                        return minor.to_string();
                    }
                }
            } else if major > 1 {
                return major.to_string();
            }
        }
    }
    "17".to_owned()
}

pub(super) fn git_available(directory: &Path) -> bool {
    Command::new("git")
        .arg("--version")
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
