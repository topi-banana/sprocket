use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::ui::ColorChoice;

use super::args::{
    AddArgs, BuildArgs, CheckArgs, FmtArgs, InitArgs, JdkArgs, LintArgs, LspArgs, MetadataArgs,
    NewArgs, OutdatedArgs, RunArgs, TestArgs, TypecheckArgs, UpdateArgs,
};

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Parser)]
#[command(
    name = "sprocket",
    version,
    about = "A Cargo-like package manager and build tool for Java and Maven",
    long_about = None,
    propagate_version = true
)]
pub(super) struct Cli {
    /// Coloring: auto, always, never
    #[arg(long, global = true, value_enum, default_value_t = ColorChoice::Auto)]
    pub(super) color: ColorChoice,

    /// Do not print status messages
    #[arg(short, long, global = true)]
    pub(super) quiet: bool,

    /// Use verbose output (-vv for very verbose output)
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub(super) verbose: u8,

    /// Run without accessing the network
    #[arg(long, global = true)]
    pub(super) offline: bool,

    /// Require Sprocket.lock to be up to date
    #[arg(long, global = true)]
    pub(super) locked: bool,

    /// Require Sprocket.lock to be up to date and prevent network access
    #[arg(long, global = true)]
    pub(super) frozen: bool,

    /// Path to Sprocket.toml
    #[arg(long, global = true, value_name = "PATH")]
    pub(super) manifest_path: Option<PathBuf>,

    /// Directory for all generated artifacts
    #[arg(long, global = true, value_name = "DIRECTORY")]
    pub(super) target_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub(super) command: Commands,
}

#[derive(Debug, Subcommand)]
pub(super) enum Commands {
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
    /// Type-check Java sources with the built-in type inference engine
    Typecheck(TypecheckArgs),
    /// Format Java source files
    Fmt(FmtArgs),
    /// Lint Java source files
    Lint(LintArgs),
    /// Run the language server on stdin/stdout
    Lsp(LspArgs),
    /// Build and execute tests
    Test(TestArgs),
    /// Run a binary of the current package
    Run(RunArgs),
    /// Remove the target directory
    Clean,
    /// Update dependencies recorded in the lock file
    Update(UpdateArgs),
    /// Check for newer versions of dependencies declared in Sprocket.toml
    Outdated(OutdatedArgs),
    /// Output the resolved dependency graph as JSON
    Metadata(MetadataArgs),
    /// Manage downloaded JDKs
    Jdk(JdkArgs),
}
