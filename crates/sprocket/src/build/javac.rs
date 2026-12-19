use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};

use crate::ui::Ui;

use super::javac_args::{build_arguments, write_argfile};
use super::jdk::jdk_tool;
use super::project::Project;

pub(crate) struct JavacInvocation<'a> {
    pub(crate) output_dir: &'a Path,
    pub(crate) generated_dir: Option<&'a Path>,
    pub(crate) source_files: &'a [PathBuf],
    pub(crate) classpath: &'a [PathBuf],
    pub(crate) processor_path: &'a [PathBuf],
    pub(crate) encoding: &'a str,
    pub(crate) release: Option<&'a str>,
    pub(crate) debug_info: bool,
    pub(crate) extra_args: &'a [String],
    pub(crate) module_path: bool,
    pub(crate) arg_file_name: &'a str,
}

pub(crate) fn run_javac(project: &Project, ui: Ui, invocation: &JavacInvocation<'_>) -> Result<()> {
    let tool = jdk_tool("javac", "SPROCKET_JAVAC");
    let arg_file_dir = invocation
        .output_dir
        .parent()
        .unwrap_or(&project.target_dir)
        .join(".sprocket");
    std::fs::create_dir_all(&arg_file_dir).with_context(|| {
        format!(
            "failed to create argument file directory `{}`",
            arg_file_dir.display()
        )
    })?;
    let arg_file = arg_file_dir.join(invocation.arg_file_name);

    let args = build_arguments(project, invocation)?;
    write_argfile(&arg_file, &args)?;

    if ui.verbose > 0 {
        let mut display = tool.display().to_string();
        for arg in &args {
            display.push(' ');
            if arg.chars().any(char::is_whitespace) {
                display.push('"');
                display.push_str(arg);
                display.push('"');
            } else {
                display.push_str(arg);
            }
        }
        ui.verbose(&format!("Running `{display}`"));
    }

    let output = Command::new(&tool)
        .arg(format!("@{}", arg_file.display()))
        .current_dir(&project.root)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            anyhow!(
                "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `javac` is on PATH or set JAVA_HOME",
                tool.display()
            )
        })?;

    if !output.stdout.is_empty() {
        let _ = std::io::stderr().write_all(&output.stdout);
    }
    if !output.stderr.is_empty() {
        let _ = std::io::stderr().write_all(&output.stderr);
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let errors = stderr
            .lines()
            .chain(stdout.lines())
            .filter(|line| line.contains("error:"))
            .count()
            .max(1);
        bail!(
            "could not compile `{}` (lib) due to {errors} previous error{}",
            project.manifest.package.name,
            if errors == 1 { "" } else { "s" }
        );
    }
    Ok(())
}
