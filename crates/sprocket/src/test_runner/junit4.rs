use anyhow::{Context, Result};

use super::execute::ExecuteContext;
use super::junit4_runner::JUNIT4_RUNNER_SOURCE;
use super::process::{compile_runner, run_java_runner};

pub(super) fn run_junit4(
    ctx: &ExecuteContext<'_>,
    classes: &[String],
    filter: Option<&str>,
) -> Result<bool> {
    let source = ctx
        .prepared
        .runner_src_dir
        .join("SprocketJUnit4Runner.java");
    std::fs::write(&source, JUNIT4_RUNNER_SOURCE).context("failed to write JUnit 4 runner")?;
    compile_runner(
        ctx.project,
        ctx.ui,
        &source,
        &ctx.prepared.runner_dir,
        &ctx.prepared.test_jars,
    )?;
    let status = run_java_runner(
        ctx.project,
        ctx.ui,
        &ctx.prepared.runner_dir,
        &ctx.prepared.test_dir,
        &ctx.build.classes_dir,
        &ctx.prepared.test_jars,
        "SprocketJUnit4Runner",
        classes,
        filter,
    )?;
    Ok(status.success())
}
