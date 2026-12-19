use std::path::Path;

use anyhow::{Result, bail};

use crate::build::Project;
use crate::manifest::WorkspaceSection;

use super::members::expand_member_pattern;

pub(super) fn compute_default_members(
    root: &Path,
    section: Option<&WorkspaceSection>,
    root_has_package: bool,
    members: &[Project],
) -> Result<Vec<usize>> {
    if let Some(section) = section
        && !section.default_members.is_empty()
    {
        let mut selected = Vec::new();
        for pattern in &section.default_members {
            let mut matched = false;
            if let Some(index) = members
                .iter()
                .position(|member| member.manifest.package.name == pattern.trim())
            {
                selected.push(index);
                matched = true;
            } else {
                for directory in expand_member_pattern(root, pattern)? {
                    if let Ok(canonical) = directory.canonicalize()
                        && let Some(index) =
                            members.iter().position(|member| member.root == canonical)
                    {
                        selected.push(index);
                        matched = true;
                    }
                }
            }
            if !matched {
                bail!("default-members pattern `{pattern}` did not match any workspace member");
            }
        }
        selected.sort_unstable();
        selected.dedup();
        return Ok(selected);
    }
    if root_has_package {
        if let Some(index) = members.iter().position(|member| member.root == root) {
            return Ok(vec![index]);
        }
    }
    Ok((0..members.len()).collect())
}
