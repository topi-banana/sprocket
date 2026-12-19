use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::classpath::compute_classpaths;
use crate::repository::RepositoryClient;
use crate::resolver::Resolution;
use crate::ui::Ui;
use crate::workspace::Workspace;

use super::classpath::materialize_classpath;
use super::compile::{CompileJob, compile_project};
use super::fingerprint::{compute_fingerprint, directory_has_entries};
use super::flags::{BuildFlags, BuildResult};
use super::jar::create_jar;
use super::main_class::resolve_jar_main_class;
use super::project::Project;

#[allow(clippy::too_many_lines)]
pub(super) fn build_package_resolved(
    project: &Project,
    workspace: &Workspace,
    resolution: &Resolution,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
    flags: BuildFlags,
    ui: Ui,
) -> Result<BuildResult> {
    let classpaths = compute_classpaths(project, workspace, resolution)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), flags.offline, ui);

    let global_profile_dir = project.global_profile_dir(flags.release);
    let work_dir = project.work_dir(flags.release);
    let output_dir = if flags.check_only {
        work_dir.join("check")
    } else {
        work_dir.join("classes")
    };
    let jar_path = global_profile_dir.join(format!("{}.jar", project.manifest.lib_name()));
    let generated_dir = work_dir.join("generated-sources");
    let fingerprint_dir = work_dir.join(".sprocket");

    let source_files = project.main_source_files()?;
    if source_files.is_empty() {
        let roots = project
            .manifest
            .main_source_roots(&project.root)
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        bail!("no Java source files found (looked in {roots})");
    }
    let resource_files = project.main_resource_files()?;
    let compile_jars = materialize_classpath(
        resolution,
        &classpaths.compile,
        &client,
        true,
        workspace_artifacts,
    )?;
    let processor_jars = materialize_classpath(
        resolution,
        &classpaths.processor,
        &client,
        true,
        workspace_artifacts,
    )?;

    let release = project
        .manifest
        .package
        .java_release(&project.manifest.build)?;
    let encoding = project
        .manifest
        .build
        .encoding
        .clone()
        .unwrap_or_else(|| "UTF-8".to_owned());
    let fingerprint = compute_fingerprint(
        project,
        flags.release,
        flags.check_only,
        resolution,
        &classpaths.compile,
        &classpaths.processor,
        &source_files,
        &resource_files,
        release.as_deref(),
        &encoding,
        workspace_artifacts,
    )?;

    let fingerprint_file = fingerprint_dir.join(if flags.check_only {
        "fingerprint-check"
    } else {
        "fingerprint-main"
    });
    let previous_fingerprint = std::fs::read_to_string(&fingerprint_file).ok();
    let output_exists = output_dir.is_dir() && directory_has_entries(&output_dir);
    let fresh = previous_fingerprint.as_deref() == Some(fingerprint.as_str()) && output_exists;

    if !fresh {
        compile_project(&CompileJob {
            project,
            output_dir: &output_dir,
            generated_dir: &generated_dir,
            fingerprint_dir: &fingerprint_dir,
            fingerprint_file: &fingerprint_file,
            fingerprint: &fingerprint,
            source_files: &source_files,
            resource_files: &resource_files,
            compile_jars: &compile_jars,
            processor_jars: &processor_jars,
            release: release.as_deref(),
            encoding: &encoding,
            flags,
            ui,
        })?;
    }

    let fresh = if flags.check_only {
        fresh
    } else {
        update_jar(
            project,
            &output_dir,
            &jar_path,
            &fingerprint_dir,
            &fingerprint,
            fresh,
        )?
    };

    Ok(BuildResult {
        profile_dir: work_dir,
        classes_dir: output_dir,
        jar_path,
        classpaths,
        fresh,
    })
}

fn update_jar(
    project: &Project,
    output_dir: &Path,
    jar_path: &Path,
    fingerprint_dir: &Path,
    fingerprint: &str,
    fresh: bool,
) -> Result<bool> {
    let jar_fingerprint_file = fingerprint_dir.join("fingerprint-jar");
    let previous_jar_fingerprint = std::fs::read_to_string(&jar_fingerprint_file).ok();
    let jar_fresh = jar_path.is_file() && previous_jar_fingerprint.as_deref() == Some(fingerprint);
    if jar_fresh {
        return Ok(fresh);
    }
    let main_class = resolve_jar_main_class(project);
    create_jar(output_dir, jar_path, main_class.as_deref())
        .with_context(|| format!("failed to create jar `{}`", jar_path.display()))?;
    std::fs::create_dir_all(fingerprint_dir).ok();
    std::fs::write(&jar_fingerprint_file, fingerprint).with_context(|| {
        format!(
            "failed to write jar fingerprint `{}`",
            jar_fingerprint_file.display()
        )
    })?;
    Ok(false)
}
