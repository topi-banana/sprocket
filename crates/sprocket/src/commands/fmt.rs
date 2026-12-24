use anyhow::{Context as _, Result, bail};

use sprocket_formatter::{FormatterConfig, format_source};

use super::Context;
use super::args::FmtArgs;
use super::source_files::collect_java_files;

pub(super) fn run(context: Context<'_>, args: &FmtArgs) -> Result<()> {
    let files = collect_java_files(context, &args.paths)?;
    if files.is_empty() {
        bail!("no Java source files found");
    }
    let config = FormatterConfig::new(args.indent_width, args.tabs);
    let mut unformatted = 0usize;
    let mut formatted_count = 0usize;
    for file in &files {
        let source = std::fs::read_to_string(file)
            .with_context(|| format!("failed to read `{}`", file.display()))?;
        let formatted = format_source(&source, &config);
        if formatted == source {
            continue;
        }
        unformatted += 1;
        if args.check {
            println!("{}", file.display());
        } else {
            std::fs::write(file, formatted)
                .with_context(|| format!("failed to write `{}`", file.display()))?;
            formatted_count += 1;
            context.ui.status("Formatted", &file.display().to_string());
        }
    }
    if args.check && unformatted > 0 {
        bail!(
            "{unformatted} file{} would be reformatted",
            if unformatted == 1 { "" } else { "s" }
        );
    }
    if !args.check && formatted_count == 0 {
        context.ui.status("Formatted", "0 files");
    }
    Ok(())
}
