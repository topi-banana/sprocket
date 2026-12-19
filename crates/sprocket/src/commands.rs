use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Parser, Subcommand};
use serde_json::json;
use walkdir::WalkDir;

use crate::build::{
    BuildFlags, ResolveFlags, build_workspace_members, resolve_workspace_project, run_main,
};
use crate::manifest::{WorkspaceSection, lookup_alias};
use crate::repository::RepositoryClient;
use crate::test_runner::{execute_tests, prepare_tests};
use crate::ui::{ColorChoice, Ui, print_error};
use crate::workspace::Workspace;

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Parser)]
#[command(
    name = "sprocket",
    version,
    about = "A Cargo-like package manager and build tool for Java and Maven",
    long_about = None,
    propagate_version = true
)]
struct Cli {
    /// Coloring: auto, always, never
    #[arg(long, global = true, value_enum, default_value_t = ColorChoice::Auto)]
    color: ColorChoice,

    /// Do not print status messages
    #[arg(short, long, global = true)]
    quiet: bool,

    /// Use verbose output (-vv for very verbose output)
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,

    /// Run without accessing the network
    #[arg(long, global = true)]
    offline: bool,

    /// Require Sprocket.lock to be up to date
    #[arg(long, global = true)]
    locked: bool,

    /// Require Sprocket.lock to be up to date and prevent network access
    #[arg(long, global = true)]
    frozen: bool,

    /// Path to Sprocket.toml
    #[arg(long, global = true, value_name = "PATH")]
    manifest_path: Option<PathBuf>,

    /// Directory for all generated artifacts
    #[arg(long, global = true, value_name = "DIRECTORY")]
    target_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Create a new Sprocket package
    New(NewArgs),
    /// Create a new Sprocket package in an existing directory
    Init(InitArgs),
    /// Add dependencies to the manifest file
    Add(AddArgs),
    /// Compile the current package
    Build(BuildArgs),
    /// Analyze the current package and report errors, but don't build the jar
    Check(CheckArgs),
    /// Build and execute tests
    Test(TestArgs),
    /// Run a binary of the current package
    Run(RunArgs),
    /// Remove the target directory
    Clean,
    /// Update dependencies recorded in the lock file
    Update(UpdateArgs),
    /// Output the resolved dependency graph as JSON
    Metadata(MetadataArgs),
}

#[derive(Debug, Args)]
struct NewArgs {
    /// Directory to create
    path: PathBuf,
    /// Create a library package
    #[arg(long, conflicts_with = "bin")]
    lib: bool,
    /// Create a binary package
    #[arg(long, conflicts_with = "lib")]
    bin: bool,
    /// Set the package name
    #[arg(long)]
    name: Option<String>,
    /// Version control system to use
    #[arg(long, value_name = "VCS")]
    vcs: Option<String>,
}

#[derive(Debug, Args)]
struct InitArgs {
    /// Directory to initialize
    path: Option<PathBuf>,
    /// Create a library package
    #[arg(long, conflicts_with = "bin")]
    lib: bool,
    /// Create a binary package
    #[arg(long, conflicts_with = "lib")]
    bin: bool,
    /// Set the package name
    #[arg(long)]
    name: Option<String>,
    /// Version control system to use
    #[arg(long, value_name = "VCS")]
    vcs: Option<String>,
}

struct Addition {
    group: String,
    artifact: String,
    requirement: String,
}

#[derive(Debug, Args)]
struct AddArgs {
    /// Dependencies to add, as `group:artifact[@version]`
    #[arg(required = true)]
    dependencies: Vec<String>,
    /// Add to [dev-dependencies]
    #[arg(long, conflicts_with = "build")]
    dev: bool,
    /// Add to [build-dependencies] (annotation processors)
    #[arg(long)]
    build: bool,
    /// Package to modify when run from a workspace root
    #[arg(short = 'p', long = "package", value_name = "SPEC")]
    package: Option<String>,
}

#[derive(Debug, Clone, Default, Args)]
struct PackageSelection {
    /// Build only the specified package(s)
    #[arg(short = 'p', long = "package", value_name = "SPEC")]
    package: Vec<String>,
    /// Build all workspace members
    #[arg(long, alias = "all")]
    workspace: bool,
}

#[derive(Debug, Args)]
struct BuildArgs {
    /// Build artifacts in release mode
    #[arg(long)]
    release: bool,
    #[command(flatten)]
    selection: PackageSelection,
}

#[derive(Debug, Args)]
struct CheckArgs {
    /// Check artifacts in release mode
    #[arg(long)]
    release: bool,
    #[command(flatten)]
    selection: PackageSelection,
}

#[derive(Debug, Args)]
struct TestArgs {
    /// Build tests in release mode
    #[arg(long)]
    release: bool,
    /// Compile tests but do not run them
    #[arg(long)]
    no_run: bool,
    #[command(flatten)]
    selection: PackageSelection,
    /// Only run tests whose class name contains this string
    filter: Option<String>,
}

#[derive(Debug, Args)]
struct RunArgs {
    /// Build in release mode
    #[arg(long)]
    release: bool,
    /// Run the binary target with this name
    #[arg(long)]
    bin: Option<String>,
    #[command(flatten)]
    selection: PackageSelection,
    /// Arguments passed to the program
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

#[derive(Debug, Args)]
struct UpdateArgs {
    /// Update only the named package (or group:artifact)
    #[arg(short, long)]
    package: Option<String>,
}

#[derive(Debug, Args)]
struct MetadataArgs {
    /// Format version (only 1 is supported)
    #[arg(long, default_value_t = 1)]
    format_version: u32,
    /// Do not include dependencies
    #[arg(long)]
    no_deps: bool,
}

pub(crate) fn run() -> i32 {
    let cli = Cli::parse();
    let ui = Ui::new(cli.quiet, cli.verbose, cli.color);
    let frozen = cli.frozen;
    let offline = cli.offline || frozen;
    let locked = cli.locked || frozen;
    let result = execute(cli, ui, offline, locked);
    match result {
        Ok(code) => code,
        Err(error) => {
            print_error(&error, ui.is_color());
            101
        }
    }
}

#[allow(clippy::too_many_lines)]
fn execute(cli: Cli, ui: Ui, offline: bool, locked: bool) -> Result<i32> {
    let manifest_path = cli.manifest_path.as_deref();
    let target_dir = cli.target_dir.as_deref();
    match cli.command {
        Commands::New(args) => {
            create_package(
                args.path.as_path(),
                args.name.as_deref(),
                args.lib,
                false,
                args.vcs.as_deref(),
                ui,
            )?;
            Ok(0)
        }
        Commands::Init(args) => {
            let path = args.path.unwrap_or_else(|| PathBuf::from("."));
            create_package(
                &path,
                args.name.as_deref(),
                args.lib,
                true,
                args.vcs.as_deref(),
                ui,
            )?;
            Ok(0)
        }
        Commands::Add(args) => {
            add_dependencies(manifest_path, target_dir, &args, offline, locked, ui)?;
            Ok(0)
        }
        Commands::Build(args) => {
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            let selected =
                workspace.select_members(&args.selection.package, args.selection.workspace)?;
            let started = Instant::now();
            build_workspace_members(
                &workspace,
                &selected,
                BuildFlags {
                    release: args.release,
                    offline,
                    locked,
                    check_only: false,
                },
                false,
                ui,
            )?;
            ui.finish(if args.release { "release" } else { "dev" }, started);
            Ok(0)
        }
        Commands::Check(args) => {
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            let selected =
                workspace.select_members(&args.selection.package, args.selection.workspace)?;
            let started = Instant::now();
            build_workspace_members(
                &workspace,
                &selected,
                BuildFlags {
                    release: args.release,
                    offline,
                    locked,
                    check_only: true,
                },
                false,
                ui,
            )?;
            ui.finish(if args.release { "release" } else { "dev" }, started);
            Ok(0)
        }
        Commands::Test(args) => {
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            let selected =
                workspace.select_members(&args.selection.package, args.selection.workspace)?;
            let started = Instant::now();
            let flags = BuildFlags {
                release: args.release,
                offline,
                locked,
                check_only: false,
            };
            let build = build_workspace_members(&workspace, &selected, flags, true, ui)?;
            let mut prepared = Vec::new();
            for &index in &selected {
                let project = &workspace.members[index];
                let name = &project.manifest.package.name;
                let build_result = build
                    .results
                    .get(name)
                    .ok_or_else(|| anyhow!("workspace member `{name}` was not built"))?;
                let tests = prepare_tests(
                    project,
                    &workspace,
                    &build.resolution,
                    &build.artifacts,
                    build_result,
                    flags,
                    ui,
                )?;
                prepared.push((index, tests));
            }
            ui.finish(if args.release { "release" } else { "dev" }, started);
            if args.no_run {
                return Ok(0);
            }
            let mut failure = false;
            for (index, tests) in &prepared {
                let project = &workspace.members[*index];
                let name = &project.manifest.package.name;
                let build_result = build
                    .results
                    .get(name)
                    .ok_or_else(|| anyhow!("workspace member `{name}` was not built"))?;
                let passed = execute_tests(
                    project,
                    &workspace,
                    &build.resolution,
                    build_result,
                    tests,
                    flags,
                    ui,
                    args.filter.as_deref(),
                )?;
                if !passed {
                    failure = true;
                }
            }
            if failure {
                bail!("test failed, to rerun pass `sprocket test`");
            }
            Ok(0)
        }
        Commands::Run(args) => {
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            let selected =
                workspace.select_members(&args.selection.package, args.selection.workspace)?;
            let member_index = select_run_member(&workspace, &selected, args.bin.as_deref())?;
            run_main(
                &workspace,
                member_index,
                BuildFlags {
                    release: args.release,
                    offline,
                    locked,
                    check_only: false,
                },
                ui,
                args.bin.as_deref(),
                &args.args,
            )
        }
        Commands::Clean => {
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            clean_target(&workspace.target_dir, ui)?;
            Ok(0)
        }
        Commands::Update(args) => {
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            if let Some(package) = &args.package {
                let ga = normalize_package_name(package);
                bail!(
                    "selective updates are not supported yet (`{ga}`); run `sprocket update` to update all dependencies"
                );
            }
            let resolution = resolve_workspace_project(
                &workspace,
                ResolveFlags {
                    offline,
                    locked,
                    update: true,
                },
                ui,
                true,
            )?;
            if !resolution.lock_changed && ui.verbose > 0 {
                ui.verbose("Lock file is already up to date");
            }
            Ok(0)
        }
        Commands::Metadata(args) => {
            if args.format_version != 1 {
                bail!(
                    "unsupported metadata format version {} (only version 1 is supported)",
                    args.format_version
                );
            }
            let workspace = Workspace::discover(manifest_path, target_dir)?;
            metadata(&workspace, offline, locked, args.no_deps, ui)?;
            Ok(0)
        }
    }
}

fn select_run_member(
    workspace: &Workspace,
    selected: &[usize],
    bin: Option<&str>,
) -> Result<usize> {
    if selected.is_empty() {
        bail!("no workspace member selected to run");
    }
    if selected.len() == 1 {
        return Ok(selected[0]);
    }
    if let Some(bin) = bin {
        let matches: Vec<usize> = selected
            .iter()
            .copied()
            .filter(|index| {
                let member = &workspace.members[*index];
                member
                    .manifest
                    .bin
                    .iter()
                    .any(|target| target.name.as_deref() == Some(bin))
                    || member.manifest.package.name == bin
            })
            .collect();
        if matches.len() == 1 {
            return Ok(matches[0]);
        }
        if matches.is_empty() {
            bail!("no bin target named `{bin}` matched any selected workspace member");
        }
        bail!(
            "bin target `{bin}` is ambiguous across selected workspace members; use `-p <package>`"
        );
    }
    bail!(
        "could not determine which workspace member to run; use `-p <package>` or run from a member directory"
    );
}

fn normalize_package_name(package: &str) -> String {
    if package.contains(':') {
        package.to_owned()
    } else if let Some((group, artifact)) = lookup_alias(package) {
        format!("{group}:{artifact}")
    } else {
        format!("{package}:{package}")
    }
}

fn select_add_member(workspace: &Workspace, package: Option<&str>) -> Result<usize> {
    if let Some(package) = package {
        return workspace.member_index_by_name(package).ok_or_else(|| {
            anyhow!(
                "package ID specification `{package}` did not match any package in workspace `{}`",
                workspace.root.display()
            )
        });
    }
    if let Some(index) = workspace.current_member {
        return Ok(index);
    }
    if !workspace.has_workspace_manifest {
        return Ok(0);
    }
    if let Some(index) = workspace
        .members
        .iter()
        .position(|member| member.root == workspace.root)
    {
        return Ok(index);
    }
    if workspace.members.len() == 1 {
        return Ok(0);
    }
    bail!(
        "could not determine which workspace member to add dependencies to\n\nhelp: run inside a member directory or pass `--manifest-path <member>/Sprocket.toml`"
    );
}

fn add_dependencies(
    manifest_path: Option<&Path>,
    target_dir: Option<&Path>,
    args: &AddArgs,
    offline: bool,
    locked: bool,
    ui: Ui,
) -> Result<()> {
    let workspace = Workspace::discover(manifest_path, target_dir)?;
    let member_index = select_add_member(&workspace, args.package.as_deref())?;
    let project = &workspace.members[member_index];
    let manifest_file = &project.manifest_path;
    let original = std::fs::read_to_string(manifest_file)
        .with_context(|| format!("failed to read `{}`", manifest_file.display()))?;
    let client = RepositoryClient::new(workspace.repositories.clone(), offline, ui);

    let mut additions = Vec::new();
    for raw in &args.dependencies {
        let (group, artifact, requirement) = parse_add_spec(raw)?;
        let requirement = match requirement {
            Some(requirement) => requirement,
            None => client
                .resolve_version_requirement(&group, &artifact, "latest.release")
                .with_context(|| {
                    format!("failed to determine latest version of `{group}:{artifact}`")
                })?,
        };
        additions.push(Addition {
            group,
            artifact,
            requirement,
        });
    }

    let section = if args.build {
        "build-dependencies"
    } else if args.dev {
        "dev-dependencies"
    } else {
        "dependencies"
    };
    let mut document: toml_edit::DocumentMut = original
        .parse()
        .with_context(|| format!("failed to parse `{}`", manifest_file.display()))?;
    {
        let root = document.as_table_mut();
        if !root.contains_key(section) {
            root.insert(section, toml_edit::Item::Table(toml_edit::Table::new()));
        }
        let table = root
            .get_mut(section)
            .and_then(toml_edit::Item::as_table_mut)
            .ok_or_else(|| anyhow!("`{section}` in Sprocket.toml is not a table"))?;
        for addition in &additions {
            let key = format!("{}:{}", addition.group, addition.artifact);
            table.insert(&key, toml_edit::value(addition.requirement.clone()));
        }
    }
    let updated = document.to_string();
    std::fs::write(manifest_file, &updated)
        .with_context(|| format!("failed to write `{}`", manifest_file.display()))?;

    let reloaded = Workspace::discover(Some(&workspace.manifest_path), target_dir)?;
    let resolution_result = resolve_workspace_project(
        &reloaded,
        ResolveFlags {
            offline,
            locked,
            update: false,
        },
        ui,
        true,
    );
    let resolution = match resolution_result {
        Ok(resolution) => resolution,
        Err(error) => {
            let _ = std::fs::write(manifest_file, &original);
            return Err(error);
        }
    };
    for addition in &additions {
        let ga = format!("{}:{}", addition.group, addition.artifact);
        let version = resolution.lockfile.find(&ga).map_or_else(
            || addition.requirement.clone(),
            |package| package.version.clone(),
        );
        ui.status("Adding", &format!("{ga} v{version} to {section}"));
    }
    Ok(())
}

fn parse_add_spec(raw: &str) -> Result<(String, String, Option<String>)> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("dependency specification must not be empty");
    }
    let (coordinate, version) = if let Some((coordinate, version)) = raw.rsplit_once('@') {
        let version = version.trim();
        if version.is_empty() {
            bail!("dependency `{raw}` has an empty version");
        }
        (coordinate.trim(), Some(version.to_owned()))
    } else {
        let mut parts = raw.split(':');
        let first = parts.next().unwrap_or_default();
        let second = parts.next();
        let third = parts.next();
        let fourth = parts.next();
        if fourth.is_some() {
            bail!("invalid dependency specification `{raw}`: expected group:artifact[@version]");
        }
        match (second, third) {
            (Some(artifact), Some(version)) if !artifact.is_empty() && !version.is_empty() => (
                raw.rsplit_once(':').map_or(raw, |(coord, _)| coord),
                Some(version.to_owned()),
            ),
            (Some(_), Some(_)) => {
                bail!("invalid dependency specification `{raw}`: expected group:artifact[@version]")
            }
            _ => {
                let _ = first;
                (raw, None)
            }
        }
    };
    let (group, artifact) = if let Some((group, artifact)) = coordinate.split_once(':') {
        let group = group.trim();
        let artifact = artifact.trim();
        if group.is_empty() || artifact.is_empty() {
            bail!("invalid dependency specification `{raw}`: expected group:artifact[@version]");
        }
        (group.to_owned(), artifact.to_owned())
    } else if let Some((group, artifact)) = lookup_alias(coordinate) {
        (group.to_owned(), artifact.to_owned())
    } else {
        (coordinate.to_owned(), coordinate.to_owned())
    };
    if group.contains(['/', '\\', '\0']) || artifact.contains(['/', '\\', '\0']) {
        bail!("invalid dependency specification `{raw}`");
    }
    Ok((group, artifact, version))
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

fn register_in_workspace(directory: &Path, ui: Ui) -> Result<bool> {
    let canonical_dir = directory
        .canonicalize()
        .with_context(|| format!("failed to resolve `{}`", directory.display()))?;
    let Some(parent) = canonical_dir.parent() else {
        return Ok(false);
    };
    let mut current = parent;
    loop {
        let manifest = current.join("Sprocket.toml");
        if manifest.is_file() {
            let text = std::fs::read_to_string(&manifest)
                .with_context(|| format!("failed to read `{}`", manifest.display()))?;
            let value: toml::Value = toml::from_str(&text)
                .with_context(|| format!("failed to parse `{}`", manifest.display()))?;
            let Some(workspace_value) = value.get("workspace") else {
                return Ok(false);
            };
            let section: WorkspaceSection =
                workspace_value.clone().try_into().with_context(|| {
                    format!("failed to parse [workspace] in `{}`", manifest.display())
                })?;
            let relative = canonical_dir
                .strip_prefix(current)
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if relative.is_empty() || relative == "." {
                return Ok(false);
            }
            if section
                .exclude
                .iter()
                .any(|pattern| crate::workspace::matches_member_pattern(pattern, &relative))
            {
                return Ok(true);
            }
            if section
                .members
                .iter()
                .any(|pattern| crate::workspace::matches_member_pattern(pattern, &relative))
            {
                return Ok(true);
            }
            let mut document: toml_edit::DocumentMut = text
                .parse()
                .with_context(|| format!("failed to parse `{}`", manifest.display()))?;
            let root = document.as_table_mut();
            let workspace_table = root
                .get_mut("workspace")
                .and_then(toml_edit::Item::as_table_mut)
                .ok_or_else(|| {
                    anyhow!("`[workspace]` in `{}` is not a table", manifest.display())
                })?;
            if !workspace_table.contains_key("members") {
                workspace_table.insert(
                    "members",
                    toml_edit::Item::Value(toml_edit::Value::Array(toml_edit::Array::new())),
                );
            }
            let members = workspace_table
                .get_mut("members")
                .and_then(toml_edit::Item::as_array_mut)
                .ok_or_else(|| {
                    anyhow!(
                        "`workspace.members` in `{}` is not an array",
                        manifest.display()
                    )
                })?;
            members.push(relative.as_str());
            std::fs::write(&manifest, document.to_string())
                .with_context(|| format!("failed to write `{}`", manifest.display()))?;
            ui.verbose(&format!(
                "Added `{relative}` to workspace members in `{}`",
                manifest.display()
            ));
            return Ok(true);
        }
        match current.parent() {
            Some(parent) => current = parent,
            None => return Ok(false),
        }
    }
}

fn detect_java_edition() -> String {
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

fn git_available(directory: &Path) -> bool {
    Command::new("git")
        .arg("--version")
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "record",
    "sealed",
    "permits",
    "var",
    "yield",
];

fn java_package_name(name: &str) -> String {
    let mut package = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            package.push(ch.to_ascii_lowercase());
        } else {
            package.push('_');
        }
    }
    if package.is_empty() || package.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        package.insert(0, '_');
    }
    if JAVA_KEYWORDS.contains(&package.as_str()) {
        package.push('_');
    }
    package
}

fn clean_target(target_dir: &Path, ui: Ui) -> Result<()> {
    if !target_dir.exists() {
        return Ok(());
    }
    let mut files = 0_u64;
    let mut bytes = 0_u64;
    for entry in WalkDir::new(target_dir).follow_links(false) {
        let entry = entry.with_context(|| format!("failed to walk `{}`", target_dir.display()))?;
        if entry.file_type().is_file() {
            files += 1;
            bytes += entry.metadata().map_or(0, |metadata| metadata.len());
        }
    }
    std::fs::remove_dir_all(target_dir)
        .with_context(|| format!("failed to remove `{}`", target_dir.display()))?;
    ui.status(
        "Removed",
        &format!("{files} files, {} total", format_bytes(bytes)),
    );
    Ok(())
}

#[allow(clippy::cast_precision_loss)]
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes}B")
    } else {
        format!("{value:.1}{}", UNITS[unit])
    }
}

#[allow(clippy::too_many_lines)]
fn metadata(
    workspace: &Workspace,
    offline: bool,
    locked: bool,
    no_deps: bool,
    ui: Ui,
) -> Result<()> {
    let resolution = if no_deps {
        None
    } else {
        Some(resolve_workspace_project(
            workspace,
            ResolveFlags {
                offline,
                locked,
                update: false,
            },
            ui,
            true,
        )?)
    };

    let mut id_by_name = std::collections::BTreeMap::new();
    for member in &workspace.members {
        id_by_name.insert(
            member.manifest.package.name.clone(),
            package_id(
                &member.manifest.package.name,
                &member.manifest.package.version,
                None,
                &member.root,
            ),
        );
    }
    if let Some(resolution) = &resolution {
        for package in &resolution.lockfile.packages {
            if package.is_root() {
                continue;
            }
            id_by_name.insert(
                package.name.clone(),
                package_id(
                    &package.name,
                    &package.version,
                    package.source.as_deref(),
                    &workspace.root,
                ),
            );
        }
    }

    let workspace_member_ids: Vec<String> = workspace
        .members
        .iter()
        .map(|member| {
            id_by_name
                .get(&member.manifest.package.name)
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let default_member_ids: Vec<String> = workspace
        .default_members
        .iter()
        .filter_map(|index| workspace_member_ids.get(*index).cloned())
        .collect();

    let mut packages = Vec::new();
    let mut nodes = Vec::new();
    for member in &workspace.members {
        let name = &member.manifest.package.name;
        let id = id_by_name.get(name).cloned().unwrap_or_default();
        let root_dependencies: Vec<serde_json::Value> = if let Some(resolution) = &resolution {
            resolution
                .lockfile
                .packages
                .iter()
                .find(|package| package.is_root() && package.name == *name)
                .map(|package| {
                    package
                        .dependencies
                        .iter()
                        .map(|dependency| dependency_json(dependency, None))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            member
                .manifest
                .dependencies
                .keys()
                .map(|key| dependency_json(key, None))
                .chain(
                    member
                        .manifest
                        .dev_dependencies
                        .keys()
                        .map(|key| dependency_json(key, Some("dev"))),
                )
                .chain(
                    member
                        .manifest
                        .build_dependencies
                        .keys()
                        .map(|key| dependency_json(key, Some("build"))),
                )
                .collect()
        };
        packages.push(json!({
            "name": name,
            "version": member.manifest.package.version,
            "id": id,
            "license": member.manifest.package.license,
            "license_file": null,
            "description": member.manifest.package.description,
            "source": null,
            "dependencies": root_dependencies,
            "targets": [{
                "kind": ["lib"],
                "crate_types": ["lib"],
                "name": member.manifest.lib_name(),
                "src_path": member
                    .manifest
                    .main_source_roots(&member.root)
                    .first()
                    .map(|path| path.display().to_string()),
                "edition": member.manifest.package.edition,
                "doc": true,
                "doctest": false,
                "test": true,
            }],
            "features": {},
            "manifest_path": member.manifest_path.display().to_string(),
            "metadata": null,
            "publish": member.manifest.package.publish,
            "authors": member.manifest.package.authors,
            "categories": member.manifest.package.categories,
            "keywords": member.manifest.package.keywords,
            "readme": member.manifest.package.readme,
            "repository": member.manifest.package.repository,
            "homepage": member.manifest.package.homepage,
            "documentation": member.manifest.package.documentation,
            "edition": member.manifest.package.edition,
            "links": null,
            "default_run": null,
            "rust_version": null,
        }));
        if let Some(resolution) = &resolution {
            let dependencies = resolution
                .lockfile
                .packages
                .iter()
                .find(|package| package.is_root() && package.name == *name)
                .map(|package| package.dependencies.clone())
                .unwrap_or_default();
            let dep_ids: Vec<String> = dependencies
                .iter()
                .filter_map(|dependency| id_by_name.get(dependency).cloned())
                .collect();
            let deps: Vec<serde_json::Value> = dependencies
                .iter()
                .filter_map(|dependency| {
                    let dep_id = id_by_name.get(dependency)?;
                    Some(json!({
                        "name": dependency,
                        "pkg": dep_id,
                        "dep_kinds": [{"kind": null, "target": null}],
                    }))
                })
                .collect();
            nodes.push(json!({
                "id": id,
                "dependencies": dep_ids,
                "deps": deps,
                "features": [],
            }));
        }
    }

    if let Some(resolution) = &resolution {
        for package in &resolution.lockfile.packages {
            if package.is_root() {
                continue;
            }
            let id = id_by_name.get(&package.name).cloned().unwrap_or_default();
            let deps: Vec<String> = package
                .dependencies
                .iter()
                .filter_map(|dependency| id_by_name.get(dependency).cloned())
                .collect();
            packages.push(json!({
                "name": package.name,
                "version": package.version,
                "id": id,
                "license": null,
                "license_file": null,
                "description": null,
                "source": package.source,
                "dependencies": package.dependencies.iter().map(|dependency| dependency_json(dependency, None)).collect::<Vec<_>>(),
                "targets": [],
                "features": {},
                "manifest_path": null,
                "metadata": null,
                "publish": null,
                "authors": [],
                "categories": [],
                "keywords": [],
                "readme": null,
                "repository": null,
                "homepage": null,
                "documentation": null,
                "edition": null,
                "links": null,
                "default_run": null,
                "rust_version": null,
                "checksum": package.checksum,
            }));
            nodes.push(json!({
                "id": id,
                "dependencies": deps,
                "deps": package.dependencies.iter().filter_map(|dependency| {
                    let dep_id = id_by_name.get(dependency)?;
                    Some(json!({
                        "name": dependency,
                        "pkg": dep_id,
                        "dep_kinds": [{"kind": null, "target": null}],
                    }))
                }).collect::<Vec<_>>(),
                "features": [],
            }));
        }
    }

    let root_id = if workspace.members.len() == 1 {
        workspace_member_ids.first().cloned()
    } else {
        None
    };
    let payload = json!({
        "packages": packages,
        "workspace_members": workspace_member_ids,
        "workspace_default_members": default_member_ids,
        "resolve": resolution.map(|_| json!({
            "nodes": nodes,
            "root": root_id,
        })),
        "target_directory": workspace.target_dir.display().to_string(),
        "version": 1,
        "workspace_root": workspace.root.display().to_string(),
        "metadata": null,
    });
    let serialized = serde_json::to_string_pretty(&payload)?;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{serialized}")?;
    Ok(())
}

fn package_id(name: &str, version: &str, source: Option<&str>, root: &Path) -> String {
    match source {
        Some(source) => format!("{source}#{name}@{version}"),
        None => format!("path+file://{}#{name}@{version}", root.display()),
    }
}

fn dependency_json(key: &str, kind: Option<&str>) -> serde_json::Value {
    let (group, artifact) = key
        .split_once(':')
        .map_or((key, key), |(group, artifact)| (group, artifact));
    json!({
        "name": format!("{group}:{artifact}"),
        "req": "*",
        "kind": kind,
        "rename": null,
        "optional": false,
        "uses_default_features": false,
        "features": [],
        "target": null,
        "registry": null,
    })
}
