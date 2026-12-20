use std::path::{Path, PathBuf};

use crate::jdk;

pub(crate) fn jdk_tool(name: &str, override_env: &str) -> PathBuf {
    if let Some(value) = std::env::var_os(override_env) {
        return PathBuf::from(value);
    }
    let executable = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(tool) = jdk::active_tool(&executable) {
        return tool;
    }
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(&executable);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    if let Some(java_home) = std::env::var_os("JAVA_HOME") {
        let candidate = Path::new(&java_home).join("bin").join(&executable);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(executable)
}
