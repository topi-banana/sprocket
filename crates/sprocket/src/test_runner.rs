use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};

use crate::build::{
    BuildFlags, BuildResult, JavacInvocation, Project, hash_path_content, jdk_tool,
    materialize_classpath, run_javac,
};
use crate::repository::{RepositoryClient, sha256_file};
use crate::resolver::Resolution;
use crate::ui::Ui;
use crate::workspace::Workspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestFramework {
    Junit4,
    Junit5,
}

pub(crate) struct PreparedTests {
    test_dir: PathBuf,
    runner_dir: PathBuf,
    runner_src_dir: PathBuf,
    test_jars: Vec<PathBuf>,
    discovered: Vec<(String, TestFramework)>,
}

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

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)]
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
    let source_display = project
        .manifest
        .test_source_roots(&project.root)
        .first()
        .map_or_else(
            || "src/test/java".to_owned(),
            |path| {
                path.strip_prefix(&project.root)
                    .unwrap_or(path)
                    .display()
                    .to_string()
            },
        );
    let test_dir_display = prepared
        .test_dir
        .strip_prefix(&project.root)
        .or_else(|_| prepared.test_dir.strip_prefix(&workspace.root))
        .unwrap_or(&prepared.test_dir)
        .display()
        .to_string();
    ui.status(
        "Running",
        &format!("unittests {source_display} ({test_dir_display})"),
    );

    if prepared.discovered.is_empty() {
        print_empty_test_summary();
        return Ok(true);
    }

    let has_junit4 = resolution.lockfile.find("junit:junit").is_some()
        || prepared
            .discovered
            .iter()
            .any(|(_, framework)| *framework == TestFramework::Junit4);

    std::fs::create_dir_all(&prepared.runner_dir).ok();
    std::fs::create_dir_all(&prepared.runner_src_dir).ok();

    let mut failure = false;
    let junit4_classes: Vec<String> = prepared
        .discovered
        .iter()
        .filter(|(_, framework)| *framework == TestFramework::Junit4)
        .map(|(name, _)| name.clone())
        .collect();
    let junit5_classes: Vec<String> = prepared
        .discovered
        .iter()
        .filter(|(_, framework)| *framework == TestFramework::Junit5)
        .map(|(name, _)| name.clone())
        .collect();

    if !junit4_classes.is_empty() && has_junit4 {
        let source = prepared.runner_src_dir.join("SprocketJUnit4Runner.java");
        std::fs::write(&source, JUNIT4_RUNNER_SOURCE).context("failed to write JUnit 4 runner")?;
        compile_runner(
            project,
            ui,
            &source,
            &prepared.runner_dir,
            &prepared.test_jars,
        )?;
        let status = run_java_runner(
            project,
            ui,
            &prepared.runner_dir,
            &prepared.test_dir,
            &build.classes_dir,
            &prepared.test_jars,
            "SprocketJUnit4Runner",
            &junit4_classes,
            filter,
        )?;
        if !status.success() {
            failure = true;
        }
    }
    if !junit5_classes.is_empty() {
        let client = RepositoryClient::new(workspace.repositories.clone(), flags.offline, ui);
        let mut extra_jars = Vec::new();
        if !build
            .classpaths
            .test
            .iter()
            .any(|entry| entry.artifact == "junit-platform-launcher")
        {
            let platform_version = find_junit_platform_version(resolution).ok_or_else(|| {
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
        let mut compile_jars = prepared.test_jars.clone();
        compile_jars.extend(extra_jars.iter().cloned());
        let source = prepared.runner_src_dir.join("SprocketJUnit5Runner.java");
        std::fs::write(&source, JUNIT5_RUNNER_SOURCE).context("failed to write JUnit 5 runner")?;
        compile_runner(project, ui, &source, &prepared.runner_dir, &compile_jars)?;
        let status = run_java_runner(
            project,
            ui,
            &prepared.runner_dir,
            &prepared.test_dir,
            &build.classes_dir,
            &compile_jars,
            "SprocketJUnit5Runner",
            &junit5_classes,
            filter,
        )?;
        if !status.success() {
            failure = true;
        }
    }
    Ok(!failure)
}

fn print_empty_test_summary() {
    println!();
    println!("running 0 tests");
    println!();
    println!(
        "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
    );
}

fn discover_test_class(path: &Path) -> Result<Option<(String, TestFramework)>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read test source `{}`", path.display()))?;
    let is_test = text.contains("@Test")
        || text.contains("org.junit.Test")
        || text.contains("org.junit.jupiter.api.Test")
        || text.contains("@ParameterizedTest")
        || text.contains("@RepeatedTest")
        || text.contains("@TestFactory")
        || text.contains("@TestTemplate")
        || text.contains("extends TestCase");
    if !is_test {
        return Ok(None);
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned();
    if stem.is_empty() || stem == "package-info" || stem == "module-info" {
        return Ok(None);
    }
    let mut package = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("package ") {
            let name = rest.split(';').next().unwrap_or("").trim();
            if !name.is_empty() {
                package = Some(name.to_owned());
            }
            break;
        }
    }
    let fqcn = match package {
        Some(package) => format!("{package}.{stem}"),
        None => stem,
    };
    let framework = if text.contains("org.junit.jupiter")
        || text.contains("@ParameterizedTest")
        || text.contains("@RepeatedTest")
        || text.contains("@TestFactory")
        || text.contains("@TestTemplate")
    {
        TestFramework::Junit5
    } else {
        TestFramework::Junit4
    };
    Ok(Some((fqcn, framework)))
}

fn find_junit_platform_version(resolution: &crate::resolver::Resolution) -> Option<String> {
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

#[allow(clippy::too_many_arguments)]
fn compute_test_fingerprint(
    project: &Project,
    resolution: &Resolution,
    test_entries: &[crate::classpath::ClasspathEntry],
    main_jar: &Path,
    test_sources: &[PathBuf],
    test_resources: &[(PathBuf, PathBuf)],
    release: Option<&str>,
    encoding: &str,
    workspace_artifacts: &BTreeMap<String, PathBuf>,
) -> Result<String> {
    let mut hasher = Sha256::new();
    hash_str(&mut hasher, "sprocket-test-fingerprint-v1");
    hash_str(&mut hasher, &project.manifest.package.name);
    hash_str(&mut hasher, &project.manifest.package.version);
    hash_str(&mut hasher, release.unwrap_or(""));
    hash_str(&mut hasher, encoding);
    if main_jar.is_file() {
        let checksum = sha256_file(main_jar)?;
        hash_str(&mut hasher, &checksum);
    }
    for entry in test_entries {
        hash_str(&mut hasher, "entry");
        hash_str(&mut hasher, &entry.group);
        hash_str(&mut hasher, &entry.artifact);
        hash_str(&mut hasher, &entry.version);
        hash_str(&mut hasher, entry.classifier.as_deref().unwrap_or(""));
        hash_str(&mut hasher, &entry.kind);
        if let Some(member) = &entry.workspace_member {
            hash_str(&mut hasher, "workspace");
            hash_str(&mut hasher, member);
            if let Some(path) = workspace_artifacts.get(member) {
                hash_str(&mut hasher, &path.to_string_lossy());
                hash_path_content(&mut hasher, path)?;
            }
        } else if let Some(package) = resolution
            .lockfile
            .find(&format!("{}:{}", entry.group, entry.artifact))
        {
            hash_str(&mut hasher, package.checksum.as_deref().unwrap_or(""));
        }
    }
    for (path, relative) in test_resources {
        hash_str(&mut hasher, "resource");
        hash_str(&mut hasher, &relative.to_string_lossy());
        let bytes = std::fs::read(path)?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    for path in test_sources {
        hash_str(&mut hasher, "source");
        let relative = path.strip_prefix(&project.root).unwrap_or(path);
        hash_str(&mut hasher, &relative.to_string_lossy());
        let bytes = std::fs::read(path)?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn hash_str(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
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

fn compile_runner(
    project: &Project,
    ui: Ui,
    source: &Path,
    runner_dir: &Path,
    classpath: &[PathBuf],
) -> Result<()> {
    let javac = jdk_tool("javac", "SPROCKET_JAVAC");
    let mut command = Command::new(&javac);
    command.arg("-d").arg(runner_dir);
    if !classpath.is_empty() {
        let joined = std::env::join_paths(classpath)
            .map_err(|error| anyhow!("failed to build classpath: {error}"))?;
        command.arg("-cp").arg(joined);
    }
    command.arg(source);
    command.current_dir(&project.root);
    if ui.verbose > 0 {
        ui.verbose(&format!("Running `{} [test runner]`", javac.display()));
    }
    let output = command.output().map_err(|error| {
        anyhow!(
            "failed to execute `{}`: {error}\n\nhelp: install a JDK and make sure `javac` is on PATH or set JAVA_HOME",
            javac.display()
        )
    })?;
    if !output.stdout.is_empty() {
        let _ = std::io::stderr().write_all(&output.stdout);
    }
    if !output.stderr.is_empty() {
        let _ = std::io::stderr().write_all(&output.stderr);
    }
    if !output.status.success() {
        bail!("failed to compile test runner");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_java_runner(
    project: &Project,
    ui: Ui,
    runner_dir: &Path,
    test_dir: &Path,
    classes_dir: &Path,
    jars: &[PathBuf],
    runner_class: &str,
    classes: &[String],
    filter: Option<&str>,
) -> Result<std::process::ExitStatus> {
    let java = jdk_tool("java", "SPROCKET_JAVA");
    let mut entries = vec![
        runner_dir.to_path_buf(),
        test_dir.to_path_buf(),
        classes_dir.to_path_buf(),
    ];
    entries.extend(jars.iter().cloned());
    let mut seen = BTreeSet::new();
    entries.retain(|path| seen.insert(path.clone()));
    let classpath = std::env::join_paths(&entries)
        .map_err(|error| anyhow!("failed to build test classpath: {error}"))?;
    if ui.verbose > 0 {
        ui.verbose(&format!(
            "Running `{} -cp <test classpath> {} {}`",
            java.display(),
            runner_class,
            classes.join(" ")
        ));
    }
    let mut command = Command::new(&java);
    if let Some(filter) = filter {
        command.arg(format!("-Dsprocket.test.filter={filter}"));
    }
    let status = command
        .arg("-cp")
        .arg(classpath)
        .arg(runner_class)
        .args(classes)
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
    Ok(status)
}

const JUNIT4_RUNNER_SOURCE: &str = r#"
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;
import org.junit.runner.Description;
import org.junit.runner.JUnitCore;
import org.junit.runner.Request;
import org.junit.runner.Result;
import org.junit.runner.notification.Failure;
import org.junit.runner.notification.RunListener;

public class SprocketJUnit4Runner {
    static int passed = 0;
    static int failed = 0;
    static int ignored = 0;
    static final Set<Description> failures = new HashSet<>();
    static long start = System.nanoTime();

    public static void main(String[] args) throws Exception {
        JUnitCore core = new JUnitCore();
        core.addListener(new RunListener() {
            @Override
            public void testStarted(Description description) {
                System.out.print("test " + description.getDisplayName() + " ... ");
            }

            @Override
            public void testFailure(Failure failure) {
                Description description = failure.getDescription();
                failures.add(description);
                System.out.println("FAILED");
                System.out.println(failure.getTrace());
                failed++;
            }

            @Override
            public void testFinished(Description description) {
                if (!failures.contains(description)) {
                    System.out.println("ok");
                    passed++;
                }
            }

            @Override
            public void testIgnored(Description description) {
                System.out.println("test " + description.getDisplayName() + " ... ignored");
                ignored++;
            }
        });
        String filter = System.getProperty("sprocket.test.filter", "");
        for (String name : args) {
            Class<?> clazz = Class.forName(name);
            if (!filter.isEmpty() && !name.contains(filter)) {
                boolean methodMatches = false;
                for (java.lang.reflect.Method method : clazz.getMethods()) {
                    if (method.getName().contains(filter)) {
                        methodMatches = true;
                        break;
                    }
                }
                if (!methodMatches) {
                    continue;
                }
            }
            Request request = Request.aClass(clazz);
            if (!filter.isEmpty()) {
                request = request.filterWith(new org.junit.runner.manipulation.Filter() {
                    @Override
                    public boolean shouldRun(Description description) {
                        if (description.isTest()) {
                            String display = description.getDisplayName();
                            return display != null && display.contains(filter);
                        }
                        for (Description child : description.getChildren()) {
                            if (shouldRun(child)) {
                                return true;
                            }
                        }
                        return false;
                    }

                    @Override
                    public String describe() {
                        return "Sprocket test filter";
                    }
                });
            }
            Result result = core.run(request);
            if (!result.wasSuccessful()) {
                // failure listener already counted failures
            }
        }
        double seconds = (System.nanoTime() - start) / 1_000_000_000.0;
        System.out.println();
        System.out.println("test result: " + (failed == 0 ? "ok" : "FAILED") + ". "
            + passed + " passed; " + failed + " failed; " + ignored + " ignored; 0 measured; 0 filtered out; finished in "
            + String.format(Locale.ROOT, "%.2fs", seconds));
        if (failed > 0) {
            System.exit(1);
        }
    }
}
"#;

const JUNIT5_RUNNER_SOURCE: &str = r#"
import java.util.Locale;
import org.junit.platform.engine.DiscoverySelector;
import org.junit.platform.launcher.Launcher;
import org.junit.platform.launcher.LauncherDiscoveryRequest;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;
import org.junit.platform.launcher.listeners.SummaryGeneratingListener;
import org.junit.platform.launcher.listeners.TestExecutionSummary;

public class SprocketJUnit5Runner {
    public static void main(String[] args) throws Exception {
        String filter = System.getProperty("sprocket.test.filter", "");
        LauncherDiscoveryRequestBuilder builder = LauncherDiscoveryRequestBuilder.request();
        for (String name : args) {
            Class<?> clazz = Class.forName(name);
            if (filter.isEmpty() || name.contains(filter)) {
                builder.selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectClass(clazz));
                continue;
            }
            for (java.lang.reflect.Method method : clazz.getDeclaredMethods()) {
                if (!method.getName().contains(filter)) {
                    continue;
                }
                boolean isTest = false;
                for (java.lang.annotation.Annotation annotation : method.getAnnotations()) {
                    if (annotation.annotationType().getSimpleName().contains("Test")) {
                        isTest = true;
                        break;
                    }
                }
                if (isTest) {
                    builder.selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectMethod(clazz, method.getName()));
                }
            }
        }
        LauncherDiscoveryRequest request = builder.build();
        Launcher launcher = LauncherFactory.create();
        SummaryGeneratingListener listener = new SummaryGeneratingListener();
        launcher.registerTestExecutionListeners(listener);
        launcher.execute(request);
        TestExecutionSummary summary = listener.getSummary();
        long failed = summary.getTestsFailedCount();
        for (TestExecutionSummary.Failure failure : summary.getFailures()) {
            System.out.println("test " + failure.getTestIdentifier().getDisplayName() + " ... FAILED");
            System.out.println(failure.getException());
        }
        long elapsedMs = summary.getTimeFinished() - summary.getTimeStarted();
        System.out.println();
        System.out.println("test result: " + (failed == 0 ? "ok" : "FAILED") + ". "
            + summary.getTestsSucceededCount() + " passed; " + failed + " failed; "
            + summary.getTestsSkippedCount() + " ignored; 0 measured; 0 filtered out; finished in "
            + String.format(Locale.ROOT, "%.2fs", elapsedMs / 1000.0));
        if (failed > 0) {
            System.exit(1);
        }
    }
}
"#;
