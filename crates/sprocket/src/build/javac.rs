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
    if invocation.processor_path.is_empty() && try_builtin_javac(project, ui, invocation)? {
        return Ok(());
    }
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

/// Try compiling with the built-in `sprocket-javac` crate. Returns `Ok(false)`
/// when the source uses a construct outside the built-in compiler's supported
/// subset so the caller can fall back to the native JDK compiler.
fn try_builtin_javac(project: &Project, ui: Ui, invocation: &JavacInvocation<'_>) -> Result<bool> {
    let mut debug_info = invocation.debug_info;
    let mut parameters = false;
    for arg in invocation.extra_args {
        match arg.as_str() {
            "-g" => debug_info = true,
            "-g:none" => debug_info = false,
            "-parameters" => parameters = true,
            _ => {}
        }
    }
    let release = invocation
        .release
        .and_then(|release| release.parse::<u32>().ok());
    let options = sprocket_javac::CompileOptions {
        release,
        debug_info,
        parameters,
    };
    let mut sources = Vec::with_capacity(invocation.source_files.len());
    for source in invocation.source_files {
        let text = std::fs::read_to_string(source)
            .with_context(|| format!("failed to read Java source `{}`", source.display()))?;
        sources.push(sprocket_javac::Source::new(
            source.to_string_lossy().into_owned(),
            text,
        ));
    }
    let result = sprocket_javac::compile(&sources, &options);
    if !result.ok() || result.classes.is_empty() {
        if ui.verbose > 1 {
            for diagnostic in &result.diagnostics {
                ui.verbose(&format!(
                    "built-in javac: {}:{}:{}: {}",
                    diagnostic.file, diagnostic.line, diagnostic.column, diagnostic.message
                ));
            }
        }
        return Ok(false);
    }
    let root = &project.root;
    for class in &result.classes {
        let path = invocation.output_dir.join(class.path());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create class directory `{}`", parent.display())
            })?;
        }
        std::fs::write(&path, &class.bytes)
            .with_context(|| format!("failed to write class file `{}`", path.display()))?;
        if ui.verbose > 1 {
            ui.verbose(&format!(
                "built-in javac wrote {} ({} bytes)",
                path.strip_prefix(root).unwrap_or(&path).display(),
                class.bytes.len()
            ));
        }
    }
    ui.verbose(&format!(
        "Compiled {} source file(s) with built-in javac",
        invocation.source_files.len()
    ));
    Ok(true)
}
