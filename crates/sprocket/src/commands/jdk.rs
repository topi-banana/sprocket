use anyhow::Result;

use crate::jdk::{self, InstallOutcome, JdkMetadata};

use super::Context;
use super::args::{JdkArgs, JdkCommands};

pub(super) fn run(context: Context<'_>, args: &JdkArgs) -> Result<()> {
    match &args.command {
        JdkCommands::Install(args) => install(context, &args.jdk_version, args.force),
        JdkCommands::List => list(),
        JdkCommands::Default(args) => default(context, &args.jdk_version),
        JdkCommands::Current => current(),
        JdkCommands::Uninstall(args) => uninstall(context, &args.jdk_version),
    }
}

fn format_jdk(version: &str, metadata: Option<&JdkMetadata>, suffix: &str) -> String {
    match metadata {
        Some(metadata) => format!(
            "{version} (Temurin {}, OpenJDK {}){suffix}",
            metadata.release, metadata.openjdk_version
        ),
        None => format!("{version}{suffix}"),
    }
}

fn install(context: Context<'_>, spec: &str, force: bool) -> Result<()> {
    let version = jdk::normalized_version(spec)?;
    let outcome = jdk::install(&version, force, context.offline, context.ui)?;
    match outcome {
        InstallOutcome::AlreadyInstalled => {
            context
                .ui
                .status("Installed", &format!("JDK {version} (already installed)"));
        }
        InstallOutcome::Installed(metadata) => {
            context
                .ui
                .status("Installed", &format_jdk(&version, Some(&metadata), ""));
        }
    }
    if jdk::stored_default_version().is_none() {
        jdk::set_default(&version)?;
        context.ui.status("Default", &format!("JDK {version}"));
    }
    Ok(())
}

fn list() -> Result<()> {
    let jdks = jdk::list_installed()?;
    if jdks.is_empty() {
        println!("No JDKs installed; run `sprocket jdk install <version>` to install one");
        return Ok(());
    }
    for jdk in jdks {
        let suffix = if jdk.is_default { " (default)" } else { "" };
        println!(
            "{}",
            format_jdk(&jdk.version, jdk.metadata.as_ref(), suffix)
        );
    }
    Ok(())
}

fn default(context: Context<'_>, spec: &str) -> Result<()> {
    let version = jdk::normalized_version(spec)?;
    jdk::set_default(&version)?;
    context.ui.status("Default", &format!("JDK {version}"));
    Ok(())
}

fn current() -> Result<()> {
    let jdk = jdk::active_jdk()?;
    let suffix = if jdk.is_default { " (default)" } else { "" };
    println!(
        "{}",
        format_jdk(&jdk.version, jdk.metadata.as_ref(), suffix)
    );
    Ok(())
}

fn uninstall(context: Context<'_>, spec: &str) -> Result<()> {
    let version = jdk::normalized_version(spec)?;
    let was_default = jdk::uninstall(&version)?;
    let suffix = if was_default { " (default)" } else { "" };
    context
        .ui
        .status("Removed", &format!("JDK {version}{suffix}"));
    Ok(())
}
