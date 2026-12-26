mod analyze;
mod collect;
mod report;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;

use crate::lockfile::Lockfile;
use crate::repository::RepositoryClient;
use crate::workspace::Workspace;

use super::Context;
use super::args::{OutdatedArgs, OutdatedFormat};

use collect::check_outdated;
use report::print_table;

#[derive(Debug, Clone)]
struct DependencyDeclaration {
    member: String,
    manifest: PathBuf,
    section: &'static str,
    group: String,
    artifact: String,
    requirement: String,
    ga: String,
}

#[derive(Debug, Serialize)]
struct OutdatedReport {
    version: u32,
    outdated: usize,
    dependencies: Vec<OutdatedDependency>,
}

#[derive(Debug, Serialize)]
struct OutdatedDependency {
    name: String,
    member: String,
    manifest: String,
    section: &'static str,
    requirement: String,
    current: String,
    latest: String,
    latest_compatible: Option<String>,
    update_available: bool,
    compatible_update_available: bool,
}

pub(super) fn run(context: Context<'_>, args: &OutdatedArgs) -> Result<i32> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let selected = workspace.select_members(&args.selection.package, args.selection.workspace)?;
    let lockfile = Lockfile::load(&workspace.lock_path)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), context.offline, context.ui);
    let report = check_outdated(&workspace, &selected, &client, lockfile.as_ref())?;
    let mut stdout = std::io::stdout().lock();
    match args.format {
        OutdatedFormat::Json => {
            serde_json::to_writer_pretty(&mut stdout, &report)?;
            writeln!(stdout)?;
        }
        OutdatedFormat::Table => print_table(&mut stdout, &report)?,
    }
    Ok(i32::from(args.exit_code && report.outdated > 0))
}
