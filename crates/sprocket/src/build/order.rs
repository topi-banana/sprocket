use std::collections::BTreeSet;

use anyhow::{Result, anyhow, bail};

use crate::resolver::{DependencySection, Resolution};
use crate::workspace::Workspace;

pub(super) fn build_order(
    workspace: &Workspace,
    resolution: &Resolution,
    selected: &[usize],
    include_dev_dependencies: bool,
) -> Result<Vec<usize>> {
    let selected_set: BTreeSet<usize> = selected.iter().copied().collect();
    let mut state = vec![0_u8; workspace.members.len()];
    let mut order = Vec::new();
    for &index in selected {
        visit_build_member(
            workspace,
            resolution,
            index,
            include_dev_dependencies,
            &selected_set,
            &mut state,
            &mut order,
        )?;
    }
    Ok(order)
}

#[allow(clippy::too_many_arguments)]
fn visit_build_member(
    workspace: &Workspace,
    resolution: &Resolution,
    index: usize,
    include_dev_dependencies: bool,
    selected: &BTreeSet<usize>,
    state: &mut [u8],
    order: &mut Vec<usize>,
) -> Result<()> {
    match state[index] {
        2 => return Ok(()),
        1 => {
            let name = &workspace.members[index].manifest.package.name;
            bail!("cyclic workspace dependency involving `{name}`");
        }
        _ => {}
    }
    state[index] = 1;
    let member = &workspace.members[index];
    let name = &member.manifest.package.name;
    let requirements = resolution.members.get(name).ok_or_else(|| {
        anyhow!("workspace member `{name}` is missing from dependency resolution")
    })?;
    let include_all_sections = include_dev_dependencies && selected.contains(&index);
    for requirement in &requirements.internal {
        if !resolution.dependency_enabled(name, &requirement.key, requirement.optional) {
            continue;
        }
        if !include_all_sections && requirement.section != DependencySection::Normal {
            continue;
        }
        let target = workspace
            .member_index_by_name(&requirement.member)
            .ok_or_else(|| {
                anyhow!(
                    "path dependency `{}` of `{name}` is not a workspace member",
                    requirement.member
                )
            })?;
        visit_build_member(
            workspace,
            resolution,
            target,
            include_dev_dependencies,
            selected,
            state,
            order,
        )?;
    }
    state[index] = 2;
    order.push(index);
    Ok(())
}
