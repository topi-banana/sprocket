use anyhow::{Result, bail};

use crate::build::{BuildFlags, run_main};
use crate::workspace::Workspace;

use super::Context;
use super::args::RunArgs;

pub(super) fn run(context: Context<'_>, args: &RunArgs) -> Result<i32> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let selected = workspace.select_members(&args.selection.package, args.selection.workspace)?;
    let member_index = select_run_member(&workspace, &selected, args.bin.as_deref())?;
    run_main(
        &workspace,
        member_index,
        BuildFlags {
            release: args.release,
            offline: context.offline,
            locked: context.locked,
            check_only: false,
        },
        &args.feature_args.options(),
        context.ui,
        args.bin.as_deref(),
        &args.args,
    )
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
