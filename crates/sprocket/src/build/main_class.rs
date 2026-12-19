use anyhow::{Result, anyhow, bail};

use crate::manifest::Manifest;

use super::java_source::{detect_main_in_file, join_class_name};
use super::project::Project;

fn configured_main_class(manifest: &Manifest) -> Option<String> {
    manifest
        .build
        .main_class
        .clone()
        .or_else(|| manifest.package.main_class.clone())
        .or_else(|| manifest.bin.iter().find_map(|bin| bin.main_class.clone()))
}

pub(super) fn resolve_jar_main_class(project: &Project) -> Option<String> {
    if let Some(main_class) = configured_main_class(&project.manifest) {
        if project.manifest.bin.len() <= 1
            || project.manifest.package.main_class.is_some()
            || project.manifest.build.main_class.is_some()
        {
            return Some(main_class);
        }
        return None;
    }
    if project.manifest.bin.len() > 1 {
        return None;
    }
    if let Some(bin) = project.manifest.bin.first() {
        if let Some(path) = &bin.path {
            if let Ok(Some((package, class))) = detect_main_in_file(&project.root.join(path)) {
                return Some(join_class_name(package.as_deref(), &class));
            }
        }
        return None;
    }
    let files = project.main_source_files().ok()?;
    let mut mains = Vec::new();
    for file in files {
        if let Ok(Some((package, class))) = detect_main_in_file(&file) {
            mains.push(join_class_name(package.as_deref(), &class));
        }
    }
    mains.sort();
    mains.dedup();
    if mains.len() == 1 { mains.pop() } else { None }
}

pub(super) fn resolve_main_class(project: &Project, bin: Option<&str>) -> Result<String> {
    if let Some(bin_name) = bin {
        let bin_config = project
            .manifest
            .bin
            .iter()
            .find(|candidate| candidate.name.as_deref() == Some(bin_name))
            .ok_or_else(|| {
                anyhow!(
                    "no bin target named `{bin_name}` in package `{}`",
                    project.manifest.package.name
                )
            })?;
        if let Some(main_class) = &bin_config.main_class {
            return Ok(main_class.clone());
        }
        if let Some(path) = &bin_config.path {
            let file = project.root.join(path);
            if let Some((package, class)) = detect_main_in_file(&file)? {
                return Ok(join_class_name(package.as_deref(), &class));
            }
        }
        bail!("bin target `{bin_name}` does not define `main-class` or a Java `path`");
    }
    if let Some(main_class) = configured_main_class(&project.manifest) {
        if project.manifest.bin.len() > 1
            && project.manifest.package.main_class.is_none()
            && project.manifest.build.main_class.is_none()
        {
            bail!(
                "package `{}` defines multiple binaries; select one with `--bin <name>`",
                project.manifest.package.name
            );
        }
        return Ok(main_class);
    }
    if project.manifest.bin.len() > 1 {
        bail!(
            "package `{}` defines multiple binaries; select one with `--bin <name>`",
            project.manifest.package.name
        );
    }
    let files = project.main_source_files()?;
    let mut mains = Vec::new();
    for file in files {
        if let Some((package, class)) = detect_main_in_file(&file)? {
            mains.push(join_class_name(package.as_deref(), &class));
        }
    }
    mains.sort();
    mains.dedup();
    match mains.len() {
        0 => bail!(
            "could not determine which main class to run\n\nhelp: set `main-class` in [package] or add a [[bin]] target with `main-class = \"...\"`"
        ),
        1 => Ok(mains.remove(0)),
        _ => bail!(
            "multiple main classes found: {}\n\nhelp: select one with `--bin` or set `main-class` in [package]",
            mains.join(", ")
        ),
    }
}
