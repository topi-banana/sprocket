use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::build::{
    BuildFlags, BuildResult, JavacInvocation, Project, materialize_classpath, run_javac,
};
use crate::repository::RepositoryClient;
use crate::resolver::Resolution;
use crate::ui::Ui;
use crate::workspace::Workspace;

use super::PreparedTests;
use super::discover::discover_test_class;
use super::fingerprint::compute_test_fingerprint;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(crate) fn prepare_tests(
    project: &Project,
    workspace: &Workspace,
    resolution: &Resolution,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
    build: &BuildResult,
    flags: BuildFlags,
    ui: Ui,
) -> Result<PreparedTests> {
    let test_sources = project.test_source_files()?;
    let test_resources = project.test_resource_files()?;
    let work_dir = build.profile_dir.clone();
    let test_dir = work_dir.join("test-classes");
    let generated_dir = work_dir.join("generated-test-sources");
    let fingerprint_dir = work_dir.join(".sprocket");
    let test_fingerprint_file = fingerprint_dir.join("fingerprint-test");

    let client = RepositoryClient::new(workspace.repositories.clone(), flags.offline, ui);
    let test_jars = materialize_classpath(
        resolution,
        &build.classpaths.test,
        &client,
        true,
        workspace_artifacts,
    )?;
    let processor_jars = materialize_classpath(
        resolution,
        &build.classpaths.processor,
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
    let test_fingerprint = compute_test_fingerprint(
        project,
        resolution,
        &build.classpaths.test,
        &build.jar_path,
        &test_sources,
        &test_resources,
        release.as_deref(),
        &encoding,
        workspace_artifacts,
    )?;
    let previous = std::fs::read_to_string(&test_fingerprint_file).ok();
    let fresh_test = previous.as_deref() == Some(test_fingerprint.as_str())
        && test_dir.is_dir()
        && std::fs::read_dir(&test_dir).is_ok_and(|mut entries| entries.next().is_some());

    if !test_sources.is_empty() && !fresh_test {
        if build.fresh {
            ui.status(
                "Compiling",
                &format!(
                    "{} v{} ({})",
                    project.manifest.package.name,
                    project.manifest.package.version,
                    project.root.display()
                ),
            );
        }
        if test_dir.exists() {
            std::fs::remove_dir_all(&test_dir).with_context(|| {
                format!(
                    "failed to clean test classes directory `{}`",
                    test_dir.display()
                )
            })?;
        }
        std::fs::create_dir_all(&test_dir).with_context(|| {
            format!(
                "failed to create test classes directory `{}`",
                test_dir.display()
            )
        })?;
        if generated_dir.exists() {
            std::fs::remove_dir_all(&generated_dir).ok();
        }
        std::fs::create_dir_all(&generated_dir).ok();

        let mut classpath = vec![build.classes_dir.clone()];
        classpath.extend(test_jars.iter().cloned());
        let mut extra_args = project.manifest.build.javac_args.clone();
        if project.manifest.build.parameters.unwrap_or(true) {
            extra_args.push("-parameters".to_owned());
        }
        let invocation = JavacInvocation {
            output_dir: &test_dir,
            generated_dir: Some(&generated_dir),
            source_files: &test_sources,
            classpath: &classpath,
            processor_path: &processor_jars,
            encoding: &encoding,
            release: release.as_deref(),
            debug_info: !flags.release,
            extra_args: &extra_args,
            module_path: false,
            arg_file_name: "javac-test.args",
        };
        run_javac(project, ui, &invocation)?;
        copy_test_resources(&test_resources, &test_dir)?;
        std::fs::create_dir_all(&fingerprint_dir).ok();
        std::fs::write(&test_fingerprint_file, &test_fingerprint).with_context(|| {
            format!(
                "failed to write test fingerprint `{}`",
                test_fingerprint_file.display()
            )
        })?;
    }

    let mut discovered = Vec::new();
    for file in &test_sources {
        if let Some(test_class) = discover_test_class(file)? {
            discovered.push(test_class);
        }
    }

    let runner_dir = fingerprint_dir.join("runner-classes");
    let runner_src_dir = fingerprint_dir.join("runner-src");
    Ok(PreparedTests {
        test_dir,
        runner_dir,
        runner_src_dir,
        test_jars,
        discovered,
    })
}

fn copy_test_resources(resources: &[(PathBuf, PathBuf)], output_dir: &Path) -> Result<()> {
    for (source, relative) in resources {
        let destination = output_dir.join(relative);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(source, destination)?;
    }
    Ok(())
}
