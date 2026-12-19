use anyhow::{Context, Result, anyhow};

use crate::repository::RepositoryClient;
use crate::resolver::Resolution;

use super::execute::ExecuteContext;
use super::junit5_runner::JUNIT5_RUNNER_SOURCE;
use super::process::{compile_runner, run_java_runner};

pub(super) fn run_junit5(
    ctx: &ExecuteContext<'_>,
    classes: &[String],
    filter: Option<&str>,
) -> Result<bool> {
    let client = RepositoryClient::new(
        ctx.workspace.repositories.clone(),
        ctx.flags.offline,
        ctx.ui,
    );
    let mut extra_jars = Vec::new();
    if !ctx
        .build
        .classpaths
        .test
        .iter()
        .any(|entry| entry.artifact == "junit-platform-launcher")
    {
        let platform_version = find_junit_platform_version(ctx.resolution).ok_or_else(|| {
            anyhow!(
                "tests use JUnit 5, but no JUnit Platform version could be determined from dependencies\n\nhelp: add `org.junit.platform:junit-platform-launcher` to [dev-dependencies]"
            )
        })?;
        let launcher = client
            .ensure_artifact(
                "org.junit.platform",
                "junit-platform-launcher",
                &platform_version,
                None,
                "jar",
                true,
            )
            .with_context(|| {
                format!(
                    "failed to download junit-platform-launcher {platform_version} required to run JUnit 5 tests"
                )
            })?;
        extra_jars.push(launcher.path);
    }
    let mut compile_jars = ctx.prepared.test_jars.clone();
    compile_jars.extend(extra_jars.iter().cloned());
    let source = ctx
        .prepared
        .runner_src_dir
        .join("SprocketJUnit5Runner.java");
    std::fs::write(&source, JUNIT5_RUNNER_SOURCE).context("failed to write JUnit 5 runner")?;
    compile_runner(
        ctx.project,
        ctx.ui,
        &source,
        &ctx.prepared.runner_dir,
        &compile_jars,
    )?;
    let status = run_java_runner(
        ctx.project,
        ctx.ui,
        &ctx.prepared.runner_dir,
        &ctx.prepared.test_dir,
        &ctx.build.classes_dir,
        &compile_jars,
        "SprocketJUnit5Runner",
        classes,
        filter,
    )?;
    Ok(status.success())
}

fn find_junit_platform_version(resolution: &Resolution) -> Option<String> {
    if let Some(package) = resolution
        .lockfile
        .packages
        .iter()
        .find(|package| package.name.starts_with("org.junit.platform:"))
    {
        return Some(package.version.clone());
    }
    if let Some(package) = resolution
        .lockfile
        .packages
        .iter()
        .find(|package| package.name.starts_with("org.junit.jupiter:"))
    {
        if let Some(rest) = package.version.strip_prefix("5.") {
            return Some(format!("1.{rest}"));
        }
    }
    None
}
