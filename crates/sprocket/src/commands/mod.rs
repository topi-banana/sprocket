mod add;
mod add_spec;
mod args;
mod clean;
mod cli;
mod create;
mod fmt;
mod jdk;
mod lint;
mod lsp_cmd;
mod metadata;
mod metadata_json;
mod naming;
mod outdated;
mod run_cmd;
mod source_files;
mod support;
mod tasks;
mod test_cmd;
mod typecheck;
mod workspace_reg;

use std::path::Path;

use anyhow::Result;
use clap::Parser;

use crate::ui::{Ui, print_error};

use cli::{Cli, Commands};

#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    manifest_path: Option<&'a Path>,
    target_dir: Option<&'a Path>,
    offline: bool,
    locked: bool,
    ui: Ui,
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

fn execute(cli: Cli, ui: Ui, offline: bool, locked: bool) -> Result<i32> {
    let context = Context {
        manifest_path: cli.manifest_path.as_deref(),
        target_dir: cli.target_dir.as_deref(),
        offline,
        locked,
        ui,
    };
    match cli.command {
        Commands::New(args) => {
            create::run_new(context, &args)?;
            Ok(0)
        }
        Commands::Init(args) => {
            create::run_init(context, &args)?;
            Ok(0)
        }
        Commands::Add(args) => {
            add::run(context, &args)?;
            Ok(0)
        }
        Commands::Build(args) => {
            tasks::build(context, &args)?;
            Ok(0)
        }
        Commands::Check(args) => {
            tasks::check(context, &args)?;
            Ok(0)
        }
        Commands::Typecheck(args) => {
            typecheck::run(context, &args)?;
            Ok(0)
        }
        Commands::Fmt(args) => {
            fmt::run(context, &args)?;
            Ok(0)
        }
        Commands::Lint(args) => {
            lint::run(context, &args)?;
            Ok(0)
        }
        Commands::Lsp(args) => {
            lsp_cmd::run(context, &args)?;
            Ok(0)
        }
        Commands::Test(args) => {
            test_cmd::run(context, &args)?;
            Ok(0)
        }
        Commands::Run(args) => run_cmd::run(context, &args),
        Commands::Clean => {
            clean::run(context)?;
            Ok(0)
        }
        Commands::Update(args) => {
            tasks::update(context, &args)?;
            Ok(0)
        }
        Commands::Outdated(args) => outdated::run(context, &args),
        Commands::Metadata(args) => {
            metadata::run(context, &args)?;
            Ok(0)
        }
        Commands::Jdk(args) => {
            jdk::run(context, &args)?;
            Ok(0)
        }
    }
}
