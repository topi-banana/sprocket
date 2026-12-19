use std::fmt::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context as _, Result, anyhow, bail};

use crate::ui::Ui;

use super::Context;
use super::args::{InitArgs, NewArgs};
use super::naming::java_package_name;
use super::support::{detect_java_edition, git_available};
use super::workspace_reg::register_in_workspace;

pub(super) fn run_new(context: Context<'_>, args: &NewArgs) -> Result<()> {
    create_package(
        args.path.as_path(),
        args.name.as_deref(),
        args.lib,
        false,
        args.vcs.as_deref(),
        context.ui,
    )
}

pub(super) fn run_init(context: Context<'_>, args: &InitArgs) -> Result<()> {
    let path = args.path.as_deref().unwrap_or_else(|| Path::new("."));
    create_package(
        path,
        args.name.as_deref(),
        args.lib,
        true,
        args.vcs.as_deref(),
        context.ui,
    )
}

fn create_package(
    path: &Path,
    name_override: Option<&str>,
    lib: bool,
    init: bool,
    vcs: Option<&str>,
    ui: Ui,
) -> Result<()> {
    let directory = if init && path == Path::new(".") {
        std::env::current_dir().context("failed to determine current directory")?
    } else if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .context("failed to determine current directory")?
            .join(path)
    };
    let manifest_path = directory.join("Sprocket.toml");
    if manifest_path.exists() {
        bail!("`{}` already exists", manifest_path.display());
    }
    if !init && directory.exists() {
        let mut entries = std::fs::read_dir(&directory)
            .with_context(|| format!("failed to read `{}`", directory.display()))?;
        if entries.next().is_some() {
            bail!("destination `{}` already exists", directory.display());
        }
    }
    std::fs::create_dir_all(&directory)
        .with_context(|| format!("failed to create `{}`", directory.display()))?;

    let name = match name_override {
        Some(name) => name.trim().to_owned(),
        None => directory
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                anyhow!(
                    "could not determine package name from `{}`",
                    directory.display()
                )
            })?,
    };
    if name.is_empty()
        || name.contains(['/', '\\', ':', '\0', '"', '\n', '\r'])
        || name == "."
        || name == ".."
    {
        bail!("package name `{name}` is not valid");
    }
    let package_name = java_package_name(&name);
    let package_path = package_name.replace('.', "/");

    let mut manifest = String::new();
    manifest.push_str("[package]\n");
    let _ = writeln!(manifest, "name = \"{name}\"");
    manifest.push_str("version = \"0.1.0\"\n");
    let _ = writeln!(manifest, "edition = \"{}\"", detect_java_edition());
    if !lib {
        let _ = writeln!(manifest, "main-class = \"{package_name}.Main\"");
    }
    manifest.push_str("\n[dependencies]\n");

    let source_dir = directory.join("src/main/java").join(&package_path);
    std::fs::create_dir_all(&source_dir)
        .with_context(|| format!("failed to create `{}`", source_dir.display()))?;
    let source_file_name = if lib { "Lib.java" } else { "Main.java" };
    let source_path = source_dir.join(source_file_name);
    if source_path.exists() {
        bail!("`{}` already exists", source_path.display());
    }
    let source = if lib {
        format!(
            "package {package_name};\n\npublic final class Lib {{\n    private Lib() {{}}\n\n    public static String greeting() {{\n        return \"Hello from {name}!\";\n    }}\n}}\n"
        )
    } else {
        format!(
            "package {package_name};\n\npublic final class Main {{\n    public static void main(String[] args) {{\n        System.out.println(\"Hello, world!\");\n    }}\n}}\n"
        )
    };
    std::fs::write(&source_path, source)
        .with_context(|| format!("failed to write `{}`", source_path.display()))?;
    std::fs::write(&manifest_path, manifest)
        .with_context(|| format!("failed to write `{}`", manifest_path.display()))?;
    let in_workspace = register_in_workspace(&directory, ui)?;
    let gitignore = directory.join(".gitignore");
    if !gitignore.exists() {
        std::fs::write(&gitignore, "/target\n").context("failed to write .gitignore")?;
    }
    if !in_workspace && !matches!(vcs, Some("none")) && git_available(&directory) {
        let _ = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&directory)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    ui.status(
        "Created",
        &format!(
            "{} `{name}` package",
            if lib {
                "library"
            } else {
                "binary (application)"
            }
        ),
    );
    Ok(())
}
