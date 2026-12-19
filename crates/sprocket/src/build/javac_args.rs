use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use super::javac::JavacInvocation;
use super::project::Project;

pub(super) fn build_arguments(
    project: &Project,
    invocation: &JavacInvocation<'_>,
) -> Result<Vec<String>> {
    let mut args: Vec<String> = vec![
        "-d".to_owned(),
        path_argument(&project.root, invocation.output_dir),
        "-encoding".to_owned(),
        invocation.encoding.to_owned(),
    ];
    if let Some(release) = invocation.release {
        args.push("--release".to_owned());
        args.push(release.to_owned());
    }
    if invocation.debug_info {
        args.push("-g".to_owned());
    }
    if let Some(generated_dir) = invocation.generated_dir {
        std::fs::create_dir_all(generated_dir).ok();
        args.push("-s".to_owned());
        args.push(path_argument(&project.root, generated_dir));
    }
    if !invocation.classpath.is_empty() {
        let joined = join_paths(invocation.classpath)?;
        if invocation.module_path {
            args.push("--module-path".to_owned());
        } else {
            args.push("-classpath".to_owned());
        }
        args.push(joined);
    }
    if !invocation.processor_path.is_empty() {
        let joined = join_paths(invocation.processor_path)?;
        args.push("-processorpath".to_owned());
        args.push(joined);
    }
    for arg in invocation.extra_args {
        args.push(arg.clone());
    }
    for source in invocation.source_files {
        args.push(path_argument(&project.root, source));
    }
    Ok(args)
}

pub(super) fn write_argfile(arg_file: &Path, args: &[String]) -> Result<()> {
    let mut content = String::new();
    for arg in args {
        content.push_str(&quote_argfile(arg));
        content.push('\n');
    }
    std::fs::write(arg_file, content)
        .with_context(|| format!("failed to write javac arguments `{}`", arg_file.display()))
}

pub(super) fn join_paths(paths: &[PathBuf]) -> Result<String> {
    let joined = std::env::join_paths(paths)
        .map_err(|error| anyhow!("failed to build classpath: {error}"))?;
    Ok(joined.to_string_lossy().into_owned())
}

fn path_argument(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn quote_argfile(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_owned();
    }
    let needs_quotes = arg
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '\\' | '#'));
    if !needs_quotes {
        return arg.to_owned();
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    for ch in arg.chars() {
        match ch {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}
