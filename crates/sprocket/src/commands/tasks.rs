use std::time::Instant;

use anyhow::{Result, bail};

use crate::build::{BuildFlags, ResolveFlags, build_workspace_members, resolve_workspace_project};
use crate::workspace::Workspace;

use super::Context;
use super::add::normalize_package_name;
use super::args::{BuildArgs, CheckArgs, PackageSelection, UpdateArgs};

pub(super) fn build(context: Context<'_>, args: &BuildArgs) -> Result<()> {
    run_build(
        context,
        &args.selection,
        &args.feature_args.options(),
        args.release,
        false,
    )
}

pub(super) fn check(context: Context<'_>, args: &CheckArgs) -> Result<()> {
    run_build(
        context,
        &args.selection,
        &args.feature_args.options(),
        args.release,
        true,
    )
}

fn run_build(
    context: Context<'_>,
    selection: &PackageSelection,
    features: &crate::features::FeatureOptions,
    release: bool,
    check_only: bool,
) -> Result<()> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let selected = workspace.select_members(&selection.package, selection.workspace)?;
    let started = Instant::now();
    build_workspace_members(
        &workspace,
        &selected,
        BuildFlags {
            release,
            offline: context.offline,
            locked: context.locked,
            check_only,
        },
        features,
        false,
        context.ui,
    )?;
    context
        .ui
        .finish(if release { "release" } else { "dev" }, started);
    Ok(())
}

pub(super) fn update(context: Context<'_>, args: &UpdateArgs) -> Result<()> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    if let Some(package) = &args.package {
        let ga = normalize_package_name(package);
        bail!(
            "selective updates are not supported yet (`{ga}`); run `sprocket update` to update all dependencies"
        );
    }
    let selected = workspace.select_members(&[], false)?;
    let resolution = resolve_workspace_project(
        &workspace,
        ResolveFlags {
            offline: context.offline,
            locked: context.locked,
            update: true,
        },
        &crate::features::FeatureOptions::default(),
        &selected,
        context.ui,
        true,
    )?;
    if !resolution.lock_changed && context.ui.verbose > 0 {
        context.ui.verbose("Lock file is already up to date");
    }
    Ok(())
}
