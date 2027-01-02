use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::features::FeatureOptions;

#[derive(Debug, Args)]
pub(super) struct NewArgs {
    /// Directory to create
    pub(super) path: PathBuf,
    /// Create a library package
    #[arg(long, conflicts_with = "bin")]
    pub(super) lib: bool,
    /// Create a binary package
    #[arg(long, conflicts_with = "lib")]
    bin: bool,
    /// Set the package name
    #[arg(long)]
    pub(super) name: Option<String>,
    /// Version control system to use
    #[arg(long, value_name = "VCS")]
    pub(super) vcs: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct InitArgs {
    /// Directory to initialize
    pub(super) path: Option<PathBuf>,
    /// Create a library package
    #[arg(long, conflicts_with = "bin")]
    pub(super) lib: bool,
    /// Create a binary package
    #[arg(long, conflicts_with = "lib")]
    bin: bool,
    /// Set the package name
    #[arg(long)]
    pub(super) name: Option<String>,
    /// Version control system to use
    #[arg(long, value_name = "VCS")]
    pub(super) vcs: Option<String>,
}

pub(super) struct Addition {
    pub(super) group: String,
    pub(super) artifact: String,
    pub(super) requirement: String,
}

#[derive(Debug, Args)]
pub(super) struct AddArgs {
    /// Dependencies to add, as `group:artifact[@version]`
    #[arg(required = true)]
    pub(super) dependencies: Vec<String>,
    /// Add to [dev-dependencies]
    #[arg(long, conflicts_with = "build")]
    pub(super) dev: bool,
    /// Add to [build-dependencies] (annotation processors)
    #[arg(long)]
    pub(super) build: bool,
    /// Mark the added dependencies as optional
    #[arg(long)]
    pub(super) optional: bool,
    /// Package to modify when run from a workspace root
    #[arg(short = 'p', long = "package", value_name = "SPEC")]
    pub(super) package: Option<String>,
}

#[derive(Debug, Clone, Default, Args)]
pub(super) struct PackageSelection {
    /// Select the specified package(s)
    #[arg(short = 'p', long = "package", value_name = "SPEC")]
    pub(super) package: Vec<String>,
    /// Select all workspace members
    #[arg(long, alias = "all")]
    pub(super) workspace: bool,
}

#[derive(Debug, Clone, Default, Args)]
pub(super) struct FeatureArgs {
    /// Space or comma separated list of features to activate
    #[arg(long, value_name = "FEATURES", action = clap::ArgAction::Append)]
    features: Vec<String>,
    /// Activate all available features
    #[arg(long)]
    all_features: bool,
    /// Do not activate the `default` feature
    #[arg(long)]
    no_default_features: bool,
}

impl FeatureArgs {
    pub(super) fn options(&self) -> FeatureOptions {
        FeatureOptions {
            features: self.features.clone(),
            all_features: self.all_features,
            no_default_features: self.no_default_features,
        }
    }
}

#[derive(Debug, Args)]
pub(super) struct BuildArgs {
    /// Build artifacts in release mode
    #[arg(long)]
    pub(super) release: bool,
    #[command(flatten)]
    pub(super) selection: PackageSelection,
    #[command(flatten)]
    pub(super) feature_args: FeatureArgs,
}

#[derive(Debug, Args)]
pub(super) struct CheckArgs {
    /// Check artifacts in release mode
    #[arg(long)]
    pub(super) release: bool,
    #[command(flatten)]
    pub(super) selection: PackageSelection,
    #[command(flatten)]
    pub(super) feature_args: FeatureArgs,
}

#[derive(Debug, Args)]
pub(super) struct TestArgs {
    /// Build tests in release mode
    #[arg(long)]
    pub(super) release: bool,
    /// Compile tests but do not run them
    #[arg(long)]
    pub(super) no_run: bool,
    #[command(flatten)]
    pub(super) selection: PackageSelection,
    #[command(flatten)]
    pub(super) feature_args: FeatureArgs,
    /// Only run tests whose class name contains this string
    pub(super) filter: Option<String>,
}

#[derive(Debug, Args)]
pub(super) struct RunArgs {
    /// Build in release mode
    #[arg(long)]
    pub(super) release: bool,
    /// Run the binary target with this name
    #[arg(long)]
    pub(super) bin: Option<String>,
    #[command(flatten)]
    pub(super) selection: PackageSelection,
    #[command(flatten)]
    pub(super) feature_args: FeatureArgs,
    /// Arguments passed to the program
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub(super) args: Vec<String>,
}

#[derive(Debug, Args)]
pub(super) struct UpdateArgs {
    /// Update only the named package (or group:artifact)
    #[arg(short, long)]
    pub(super) package: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(super) enum OutdatedFormat {
    Table,
    Json,
}

#[derive(Debug, Args)]
pub(super) struct OutdatedArgs {
    #[command(flatten)]
    pub(super) selection: PackageSelection,
    /// Output format
    #[arg(long, value_enum, default_value_t = OutdatedFormat::Table)]
    pub(super) format: OutdatedFormat,
    /// Exit with status 1 when dependency updates are available
    #[arg(long)]
    pub(super) exit_code: bool,
}

#[derive(Debug, Args)]
pub(super) struct MetadataArgs {
    /// Format version (only 1 is supported)
    #[arg(long, default_value_t = 1)]
    pub(super) format_version: u32,
    /// Do not include dependencies
    #[arg(long)]
    pub(super) no_deps: bool,
    #[command(flatten)]
    pub(super) feature_args: FeatureArgs,
}

#[derive(Debug, Args)]
pub(super) struct JdkArgs {
    #[command(subcommand)]
    pub(super) command: JdkCommands,
}

#[derive(Debug, Subcommand)]
pub(super) enum JdkCommands {
    /// Download and install a Temurin JDK
    Install(JdkInstallArgs),
    /// List installed JDKs
    List,
    /// Set the default JDK used by Sprocket
    Default(JdkVersionArgs),
    /// Show the active JDK
    Current,
    /// Remove an installed JDK
    Uninstall(JdkVersionArgs),
}

#[derive(Debug, Args)]
pub(super) struct JdkInstallArgs {
    /// JDK major version to install (for example, 21)
    #[arg(value_name = "VERSION")]
    pub(super) jdk_version: String,
    /// Reinstall even if this version is already installed
    #[arg(long)]
    pub(super) force: bool,
}

#[derive(Debug, Args)]
pub(super) struct JdkVersionArgs {
    /// JDK major version (for example, 21)
    #[arg(value_name = "VERSION")]
    pub(super) jdk_version: String,
}

#[derive(Debug, Args)]
pub(super) struct TypecheckArgs {
    /// Files or directories to check (defaults to workspace sources)
    pub(super) paths: Vec<PathBuf>,
}

#[derive(Debug, Args)]
pub(super) struct FmtArgs {
    /// Check formatting without writing files
    #[arg(long)]
    pub(super) check: bool,
    /// Spaces per indentation level
    #[arg(long, default_value_t = 4)]
    pub(super) indent_width: usize,
    /// Indent with tabs instead of spaces
    #[arg(long)]
    pub(super) tabs: bool,
    /// Files or directories to format (defaults to workspace sources)
    pub(super) paths: Vec<PathBuf>,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Args)]
pub(super) struct LintArgs {
    /// Disable the unused-variable lint
    #[arg(long)]
    pub(super) no_unused_variables: bool,
    /// Disable the empty-block lint
    #[arg(long)]
    pub(super) no_empty_block: bool,
    /// Disable the naming lint
    #[arg(long)]
    pub(super) no_naming: bool,
    /// Disable type error reporting
    #[arg(long)]
    pub(super) no_type_errors: bool,
    /// Disable the nullability lint
    #[arg(long)]
    pub(super) no_nullability: bool,
    /// Nullability mode: `enforce`, `nullable`, or `non-null`
    #[arg(long, value_name = "MODE")]
    pub(super) nullability: Option<String>,
    /// Files or directories to lint (defaults to workspace sources)
    pub(super) paths: Vec<PathBuf>,
}

#[derive(Debug, Args)]
pub(super) struct LspArgs {
    /// Use stdio transport (accepted for editor compatibility)
    #[arg(long)]
    stdio: bool,
}
