use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Result, anyhow, bail};

use crate::build::{Project, jdk_tool};
use crate::ui::Ui;

pub(super) fn compile_runner(
    project: &Project,
    ui: Ui,
    source: &Path,
    runner_dir: &Path,
    classpath: &[PathBuf],
) -> Result<()> {
    let javac = jdk_tool("javac", "SPROCKET_JAVAC");
    let mut command = Command::new(&javac);
    command.arg("-d").arg(runner_dir);
    if !classpath.is_empty() {
        let joined = std::env::join_paths(classpath)
            .map_err(|error| anyhow!("failed to build classpath: {error}"))?;
        command.arg("-cp").arg(joined);
    }
    command.arg(source);
    command.current_dir(&project.root);
    if ui.verbose > 0 {
        ui.verbose(&format!("Running `{} [test runner]`", javac.display()));
    }
    let output = command.output().map_err(|error| {
        anyhow!(
            "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `javac` is on PATH or set JAVA_HOME",
            javac.display()
        )
    })?;
    if !output.stdout.is_empty() {
        let _ = std::io::stderr().write_all(&output.stdout);
    }
    if !output.stderr.is_empty() {
        let _ = std::io::stderr().write_all(&output.stderr);
    }
    if !output.status.success() {
        bail!("failed to compile test runner");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_java_runner(
    project: &Project,
    ui: Ui,
    runner_dir: &Path,
    test_dir: &Path,
    classes_dir: &Path,
    jars: &[PathBuf],
    runner_class: &str,
    classes: &[String],
    filter: Option<&str>,
) -> Result<std::process::ExitStatus> {
    let java = jdk_tool("java", "SPROCKET_JAVA");
    let mut entries = vec![
        runner_dir.to_path_buf(),
        test_dir.to_path_buf(),
        classes_dir.to_path_buf(),
    ];
    entries.extend(jars.iter().cloned());
    let mut seen = BTreeSet::new();
    entries.retain(|path| seen.insert(path.clone()));
    let classpath = std::env::join_paths(&entries)
        .map_err(|error| anyhow!("failed to build test classpath: {error}"))?;
    if ui.verbose > 0 {
        ui.verbose(&format!(
            "Running `{} -cp <test classpath> {} {}`",
            java.display(),
            runner_class,
            classes.join(" ")
        ));
    }
    let mut command = Command::new(&java);
    if let Some(filter) = filter {
        command.arg(format!("-Dsprocket.test.filter={filter}"));
    }
    let status = command
        .arg("-cp")
        .arg(classpath)
        .arg(runner_class)
        .args(classes)
        .current_dir(&project.root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|error| {
            anyhow!(
                "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `java` is on PATH or set JAVA_HOME",
                java.display()
            )
        })?;
    Ok(status)
}
