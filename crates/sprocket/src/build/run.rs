use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Result, anyhow};

use crate::features::FeatureOptions;
use crate::repository::RepositoryClient;
use crate::ui::Ui;
use crate::workspace::Workspace;

use super::classpath::materialize_classpath;
use super::flags::BuildFlags;
use super::javac_args::join_paths;
use super::jdk::jdk_tool;
use super::main_class::resolve_main_class;
use super::workspace::build_workspace_members;

pub(crate) fn run_main(
    workspace: &Workspace,
    member_index: usize,
    flags: BuildFlags,
    feature_options: &FeatureOptions,
    ui: Ui,
    bin: Option<&str>,
    run_args: &[String],
) -> Result<i32> {
    let started = Instant::now();
    let build = build_workspace_members(
        workspace,
        &[member_index],
        flags,
        feature_options,
        false,
        ui,
    )?;
    ui.finish(if flags.release { "release" } else { "dev" }, started);
    let project = &workspace.members[member_index];
    let member_name = &project.manifest.package.name;
    let result = build
        .results
        .get(member_name)
        .ok_or_else(|| anyhow!("workspace member `{member_name}` was not built"))?;
    let main_class = resolve_main_class(project, bin)?;
    let client = RepositoryClient::new(workspace.repositories.clone(), flags.offline, ui);
    let runtime_files = materialize_classpath(
        &build.resolution,
        &result.classpaths.runtime,
        &client,
        true,
        &build.artifacts,
    )?;
    let mut classpath_entries = vec![result.classes_dir.clone()];
    classpath_entries.extend(runtime_files);
    let classpath = join_paths(&classpath_entries)?;
    let java = jdk_tool("java", "SPROCKET_JAVA");
    let display_classpath = if classpath.chars().count() > 90 {
        let first = classpath_entries
            .first()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        format!("{first}:… ({} entries)", classpath_entries.len())
    } else {
        classpath.clone()
    };
    ui.status(
        "Running",
        &format!(
            "`{} -cp {} {}`",
            java.display(),
            display_classpath,
            main_class
        ),
    );
    if ui.verbose > 0 {
        let mut debug_args = vec!["-cp".to_owned(), classpath.clone(), main_class.clone()];
        debug_args.extend(run_args.iter().cloned());
        ui.verbose(&format!(
            "Running `{} {}`",
            java.display(),
            debug_args.join(" ")
        ));
    }
    let status = Command::new(&java)
        .arg("-cp")
        .arg(&classpath)
        .arg(&main_class)
        .args(run_args)
        .current_dir(&project.root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|error| {
            anyhow!(
                "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `java` is on PATH or set JAVA_HOME",
                java.display()
            )
        })?;
    Ok(exit_code(status))
}

fn exit_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}
