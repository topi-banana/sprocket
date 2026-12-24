use anyhow::{Context as _, Result, bail};

use super::Context;
use super::args::TypecheckArgs;
use super::source_files::{collect_java_files, line_column};
use sprocket_cst::parse as parse_cst;

pub(super) fn run(context: Context<'_>, args: &TypecheckArgs) -> Result<()> {
    let files = collect_java_files(context, &args.paths)?;
    if files.is_empty() {
        bail!("no Java source files found");
    }
    let mut errors = 0usize;
    for file in &files {
        let source = std::fs::read_to_string(file)
            .with_context(|| format!("failed to read `{}`", file.display()))?;
        let parsed = parse_cst(&source);
        for error in parsed.errors() {
            let (line, column) = line_column(&source, error.range.start());
            println!(
                "{}:{line}:{column}: error: {} [syntax]",
                file.display(),
                error.message
            );
            errors += 1;
        }
        let result = sprocket_types::infer_source(&source);
        for diagnostic in &result.diagnostics {
            let (line, column) = line_column(&source, diagnostic.range.start());
            println!(
                "{}:{line}:{column}: error: {} [{}]",
                file.display(),
                diagnostic.message,
                diagnostic.code
            );
            errors += 1;
        }
    }
    context
        .ui
        .verbose(&format!("type-checked {} file(s)", files.len()));
    if errors > 0 {
        bail!(
            "found {errors} type error{}",
            if errors == 1 { "" } else { "s" }
        );
    }
    Ok(())
}
