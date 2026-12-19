use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::ui::Ui;

use super::files::copy_resources;
use super::flags::BuildFlags;
use super::javac::{JavacInvocation, run_javac};
use super::project::Project;

pub(super) struct CompileJob<'a> {
    pub(super) project: &'a Project,
    pub(super) output_dir: &'a Path,
    pub(super) generated_dir: &'a Path,
    pub(super) fingerprint_dir: &'a Path,
    pub(super) fingerprint_file: &'a Path,
    pub(super) fingerprint: &'a str,
    pub(super) source_files: &'a [PathBuf],
    pub(super) resource_files: &'a [(PathBuf, PathBuf)],
    pub(super) compile_jars: &'a [PathBuf],
    pub(super) processor_jars: &'a [PathBuf],
    pub(super) release: Option<&'a str>,
    pub(super) encoding: &'a str,
    pub(super) flags: BuildFlags,
    pub(super) ui: Ui,
}

pub(super) fn compile_project(job: &CompileJob<'_>) -> Result<()> {
    let project = job.project;
    let ui = job.ui;
    let label = if job.flags.check_only {
        "Checking"
    } else {
        "Compiling"
    };
    ui.status(
        label,
        &format!(
            "{} v{} ({})",
            project.manifest.package.name,
            project.manifest.package.version,
            project.root.display()
        ),
    );
    if job.output_dir.exists() {
        std::fs::remove_dir_all(job.output_dir).with_context(|| {
            format!(
                "failed to clean output directory `{}`",
                job.output_dir.display()
            )
        })?;
    }
    std::fs::create_dir_all(job.output_dir).with_context(|| {
        format!(
            "failed to create output directory `{}`",
            job.output_dir.display()
        )
    })?;
    if job.generated_dir.exists() {
        std::fs::remove_dir_all(job.generated_dir).ok();
    }
    std::fs::create_dir_all(job.generated_dir).with_context(|| {
        format!(
            "failed to create generated sources directory `{}`",
            job.generated_dir.display()
        )
    })?;

    let mut extra_args = project.manifest.build.javac_args.clone();
    if project.manifest.build.parameters.unwrap_or(true) {
        extra_args.push("-parameters".to_owned());
    }
    let module_path = job.source_files.iter().any(|path| {
        path.file_name()
            .is_some_and(|name| name == "module-info.java")
    });
    run_javac(
        project,
        ui,
        &JavacInvocation {
            output_dir: job.output_dir,
            generated_dir: Some(job.generated_dir),
            source_files: job.source_files,
            classpath: job.compile_jars,
            processor_path: job.processor_jars,
            encoding: job.encoding,
            release: job.release,
            debug_info: !job.flags.release,
            extra_args: &extra_args,
            module_path,
            arg_file_name: if job.flags.check_only {
                "javac-check.args"
            } else {
                "javac-main.args"
            },
        },
    )?;

    copy_resources(job.resource_files, job.output_dir)?;
    std::fs::create_dir_all(job.fingerprint_dir).with_context(|| {
        format!(
            "failed to create fingerprint directory `{}`",
            job.fingerprint_dir.display()
        )
    })?;
    std::fs::write(job.fingerprint_file, job.fingerprint).with_context(|| {
        format!(
            "failed to write fingerprint `{}`",
            job.fingerprint_file.display()
        )
    })?;
    Ok(())
}
