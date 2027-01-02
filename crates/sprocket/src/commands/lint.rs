use anyhow::{Context as _, Result, bail};
use sprocket_linter::{LintLevel, Nullability, NullabilityRule, Severity, lint_source};

use super::Context;
use super::args::LintArgs;
use super::source_files::{collect_java_files, line_column};

pub(super) fn run(context: Context<'_>, args: &LintArgs) -> Result<()> {
    let files = collect_java_files(context, &args.paths)?;
    if files.is_empty() {
        bail!("no Java source files found");
    }
    let mut config = crate::lint_config::load(context.manifest_path, context.target_dir)?;
    if args.no_unused_variables {
        config.unused_variables = false;
    }
    if args.no_empty_block {
        config.empty_block = false;
    }
    if args.no_naming {
        config.naming = false;
    }
    if args.no_type_errors {
        config.type_errors = false;
    }
    if args.no_nullability {
        config.nullability_level = LintLevel::Allow;
    }
    if let Some(mode) = args.nullability.as_deref() {
        config.nullability = parse_nullability_mode(mode)?;
        if matches!(config.nullability_level, LintLevel::Allow) {
            config.nullability_level = LintLevel::Deny;
        }
    }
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

fn parse_nullability_mode(mode: &str) -> Result<NullabilityRule> {
    let normalized: String = mode
        .chars()
        .filter(|ch| !matches!(ch, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect();
    match normalized.as_str() {
        "enforce" => Ok(NullabilityRule::Enforce),
        "nullable" => Ok(NullabilityRule::Default(Nullability::Nullable)),
        "nonnull" => Ok(NullabilityRule::Default(Nullability::NonNull)),
        _ => bail!(
            "invalid nullability mode `{mode}`: expected `enforce`, `nullable`, or `non-null`"
        ),
    }
}
