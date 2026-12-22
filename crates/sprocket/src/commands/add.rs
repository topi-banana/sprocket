use anyhow::{Context as _, Result, anyhow, bail};

use crate::build::{ResolveFlags, resolve_workspace_project};
use crate::manifest::lookup_alias;
use crate::repository::RepositoryClient;
use crate::workspace::Workspace;

use super::Context;
use super::add_spec::parse_add_spec;
use super::args::{AddArgs, Addition};

pub(super) fn run(context: Context<'_>, args: &AddArgs) -> Result<()> {
    let workspace = Workspace::discover(context.manifest_path, context.target_dir)?;
    let member_index = select_add_member(&workspace, args.package.as_deref())?;
    let project = &workspace.members[member_index];
    let manifest_file = &project.manifest_path;
    let original = std::fs::read_to_string(manifest_file)
        .with_context(|| format!("failed to read `{}`", manifest_file.display()))?;
    let client = RepositoryClient::new(workspace.repositories.clone(), context.offline, context.ui);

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
            if args.optional {
                let mut inline = toml_edit::InlineTable::new();
                inline.insert("version", addition.requirement.clone().into());
                inline.insert("optional", true.into());
                table.insert(&key, toml_edit::Value::InlineTable(inline).into());
            } else {
                table.insert(&key, toml_edit::value(addition.requirement.clone()));
            }
        }
    }
    let updated = document.to_string();
    std::fs::write(manifest_file, &updated)
        .with_context(|| format!("failed to write `{}`", manifest_file.display()))?;

    let reloaded = Workspace::discover(Some(&workspace.manifest_path), context.target_dir)?;
    let resolution_result = resolve_workspace_project(
        &reloaded,
        ResolveFlags {
            offline: context.offline,
            locked: context.locked,
            update: false,
        },
        &crate::features::FeatureOptions::default(),
        &[member_index],
        context.ui,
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
        context
            .ui
            .status("Adding", &format!("{ga} v{version} to {section}"));
    }
    Ok(())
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
    )
}

pub(super) fn normalize_package_name(package: &str) -> String {
    if package.contains(':') {
        package.to_owned()
    } else if let Some((group, artifact)) = lookup_alias(package) {
        format!("{group}:{artifact}")
    } else {
        format!("{package}:{package}")
    }
}
