use anyhow::Result;

use crate::build::{BuildFlags, BuildResult, Project};
use crate::resolver::Resolution;
use crate::ui::Ui;
use crate::workspace::Workspace;

use super::junit4::run_junit4;
use super::junit5::run_junit5;
use super::{PreparedTests, TestFramework};

pub(super) struct ExecuteContext<'a> {
    pub(super) project: &'a Project,
    pub(super) workspace: &'a Workspace,
    pub(super) resolution: &'a Resolution,
    pub(super) build: &'a BuildResult,
    pub(super) prepared: &'a PreparedTests,
    pub(super) flags: BuildFlags,
    pub(super) ui: Ui,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_tests(
    project: &Project,
    workspace: &Workspace,
    resolution: &Resolution,
    build: &BuildResult,
    prepared: &PreparedTests,
    flags: BuildFlags,
    ui: Ui,
    filter: Option<&str>,
) -> Result<bool> {
    let context = ExecuteContext {
        project,
        workspace,
        resolution,
        build,
        prepared,
        flags,
        ui,
    };
    context.run(filter)
}

impl ExecuteContext<'_> {
    fn run(&self, filter: Option<&str>) -> Result<bool> {
        let source_display = self
            .project
            .manifest
            .test_source_roots(&self.project.root)
            .first()
            .map_or_else(
                || "src/test/java".to_owned(),
                |path| {
                    path.strip_prefix(&self.project.root)
                        .unwrap_or(path)
                        .display()
                        .to_string()
                },
            );
        let test_dir_display = self
            .prepared
            .test_dir
            .strip_prefix(&self.project.root)
            .or_else(|_| self.prepared.test_dir.strip_prefix(&self.workspace.root))
            .unwrap_or(&self.prepared.test_dir)
            .display()
            .to_string();
        self.ui.status(
            "Running",
            &format!("unittests {source_display} ({test_dir_display})"),
        );

        if self.prepared.discovered.is_empty() {
            print_empty_test_summary();
            return Ok(true);
        }

        let has_junit4 = self.resolution.lockfile.find("junit:junit").is_some()
            || self
                .prepared
                .discovered
                .iter()
                .any(|(_, framework)| *framework == TestFramework::Junit4);

        std::fs::create_dir_all(&self.prepared.runner_dir).ok();
        std::fs::create_dir_all(&self.prepared.runner_src_dir).ok();

        let mut failure = false;
        let junit4_classes = classes_for(self.prepared, TestFramework::Junit4);
        let junit5_classes = classes_for(self.prepared, TestFramework::Junit5);

        if !junit4_classes.is_empty() && has_junit4 && !run_junit4(self, &junit4_classes, filter)? {
            failure = true;
        }
        if !junit5_classes.is_empty() && !run_junit5(self, &junit5_classes, filter)? {
            failure = true;
        }
        Ok(!failure)
    }
}

fn classes_for(prepared: &PreparedTests, framework: TestFramework) -> Vec<String> {
    prepared
        .discovered
        .iter()
        .filter(|(_, candidate)| *candidate == framework)
        .map(|(name, _)| name.clone())
        .collect()
}

fn print_empty_test_summary() {
    println!();
    println!("running 0 tests");
    println!();
    println!(
        "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
    );
}
