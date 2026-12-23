use anyhow::{Context as _, Result, bail};

use sprocket_linter::{LinterConfig, Severity, lint_source};

use super::Context;
use super::args::LintArgs;
use super::source_files::{collect_java_files, line_column};

pub(super) fn run(context: Context<'_>, args: &LintArgs) -> Result<()> {
    let files = collect_java_files(context, &args.paths)?;
    if files.is_empty() {
        bail!("no Java source files found");
    }
    let config = LinterConfig {
        unused_variables: !args.no_unused_variables,
        empty_block: !args.no_empty_block,
        naming: !args.no_naming,
        type_errors: !args.no_type_errors,
    };
    let mut errors = 0usize;
    let mut warnings = 0usize;
    for file in &files {
        let source = std::fs::read_to_string(file)
            .with_context(|| format!("failed to read `{}`", file.display()))?;
        for diagnostic in lint_source(&source, &config) {
            let (line, column) = line_column(&source, diagnostic.range.start());
            let severity = match diagnostic.severity {
                Severity::Error => {
                    errors += 1;
                    "error"
                }
                Severity::Warning => {
                    warnings += 1;
                    "warning"
                }
                Severity::Info => "info",
            };
            println!(
                "{}:{line}:{column}: {severity}: {} [{}]",
                file.display(),
                diagnostic.message,
                diagnostic.rule
            );
        }
    }
    context.ui.verbose(&format!(
        "linted {} file(s): {errors} error(s), {warnings} warning(s)",
        files.len()
    ));
    if errors > 0 {
        bail!("found {errors} error{}", if errors == 1 { "" } else { "s" });
    }
    Ok(())
}
