//! Command-line driver for the built-in `sprocket-javac` compiler.
//!
//! This binary is primarily used by the compatibility benchmark and provides a
//! small `javac`-compatible interface for the supported Java subset.
#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sprocket_javac::{CompileOptions, Source, compile};

struct Args {
    output: PathBuf,
    options: CompileOptions,
    sources: Vec<PathBuf>,
}

fn usage() -> &'static str {
    "usage: sprocket-javac [-d DIR] [--release N] [-g] [-parameters] SOURCE.java...\n"
}

fn parse_args() -> Result<Args, String> {
    let mut output = PathBuf::from(".");
    let mut options = CompileOptions::default();
    let mut sources = Vec::new();
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let text = arg
            .to_str()
            .ok_or_else(|| "arguments must be valid UTF-8".to_owned())?;
        match text {
            "-h" | "--help" => return Err(usage().to_owned()),
            "-d" => {
                let dir = args
                    .next()
                    .ok_or_else(|| "missing directory after -d".to_owned())?;
                output = PathBuf::from(dir);
            }
            "--release" => {
                let value = args
                    .next()
                    .ok_or_else(|| "missing release after --release".to_owned())?;
                let release = value
                    .to_str()
                    .and_then(|value| value.parse::<u32>().ok())
                    .ok_or_else(|| "invalid --release value".to_owned())?;
                options.release = Some(release);
            }
            "-g" => options.debug_info = true,
            "-parameters" => options.parameters = true,
            _ if text.starts_with('-') => {
                return Err(format!("unsupported option: {text}\n{}", usage()));
            }
            _ => sources.push(PathBuf::from(arg)),
        }
    }
    if sources.is_empty() {
        return Err("no source files provided".to_owned());
    }
    Ok(Args {
        output,
        options,
        sources,
    })
}

fn read_sources(paths: &[PathBuf]) -> Result<Vec<Source>, String> {
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        sources.push(Source::new(path.to_string_lossy().into_owned(), text));
    }
    Ok(sources)
}

fn write_classes(output: &Path, result: &sprocket_javac::CompileResult) -> Result<(), String> {
    for class in &result.classes {
        let path = output.join(class.path());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::write(&path, &class.bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    let sources = match read_sources(&args.sources) {
        Ok(sources) => sources,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(1);
        }
    };
    let result = compile(&sources, &args.options);
    if !result.ok() {
        for diagnostic in &result.diagnostics {
            eprintln!(
                "{}:{}:{}: error: {}",
                diagnostic.file, diagnostic.line, diagnostic.column, diagnostic.message
            );
        }
        return ExitCode::from(1);
    }
    if let Err(message) = write_classes(&args.output, &result) {
        eprintln!("{message}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
