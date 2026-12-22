use std::time::Instant;

use anyhow::{Result, anyhow, bail};

use crate::build::{BuildFlags, build_workspace_members};
use crate::test_runner::{execute_tests, prepare_tests};
use crate::workspace::Workspace;

use super::Context;
use super::args::TestArgs;

pub(super) fn run(context: Context<'_>, args: &TestArgs) -> Result<()> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let selected = workspace.select_members(&args.selection.package, args.selection.workspace)?;
    let started = Instant::now();
    let flags = BuildFlags {
        release: args.release,
        offline: context.offline,
        locked: context.locked,
        check_only: false,
    };
    let feature_options = args.feature_args.options();
    let build = build_workspace_members(
        &workspace,
        &selected,
        flags,
        &feature_options,
        true,
        context.ui,
    )?;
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
            context.ui,
        )?;
        prepared.push((index, tests));
    }
    context
        .ui
        .finish(if args.release { "release" } else { "dev" }, started);
    if args.no_run {
        return Ok(());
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
            context.ui,
            args.filter.as_deref(),
        )?;
        if !passed {
            failure = true;
        }
    }
    if failure {
        bail!("test failed, to rerun pass `sprocket test`");
    }
    Ok(())
}
