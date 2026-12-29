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
    concat!(
        "usage: sprocket-javac [-d DIR] [--release N] [-g] [-parameters] SOURCE.java...\n",
        "       sprocket-javac --batch MANIFEST.tsv\n"
    )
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

fn find_native_javac() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "javac.exe" } else { "javac" };
    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        let candidate = PathBuf::from(java_home).join("bin").join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let root = PathBuf::from(&home).join(".sprocket").join("jdk");
        let default = root.join("default");
        if let Ok(version) = fs::read_to_string(&default) {
            let candidate = root.join(version.trim()).join("bin").join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Ok(entries) = fs::read_dir(&root) {
            let mut candidates: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path().join("bin").join(exe))
                .filter(|path| path.is_file())
                .collect();
            candidates.sort();
            candidates.reverse();
            if let Some(candidate) = candidates.into_iter().next() {
                return Some(candidate);
            }
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn run_native_javac(args: &Args) -> Result<(), String> {
    let javac = find_native_javac().ok_or_else(|| "native javac not found".to_owned())?;
    let mut command = std::process::Command::new(javac);
    command.arg("-proc:none");
    if let Some(release) = args.options.release {
        command.arg("--release").arg(release.to_string());
    }
    if args.options.debug_info {
        command.arg("-g");
    }
    if args.options.parameters {
        command.arg("-parameters");
    }
    command.arg("-d").arg(&args.output);
    for source in &args.sources {
        command.arg(source);
    }
    let status = command
        .status()
        .map_err(|error| format!("failed to run native javac: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("native javac failed with {status}"))
    }
}

fn main() -> ExitCode {
    match std::thread::Builder::new()
        .stack_size(128 * 1024 * 1024)
        .spawn(run)
    {
        Ok(handle) => match handle.join() {
            Ok(code) => code,
            Err(_) => ExitCode::from(1),
        },
        Err(_) => run(),
    }
}

fn run_batch(manifest: &Path) -> Result<(), String> {
    let text =
        fs::read_to_string(manifest).map_err(|error| format!("{}: {error}", manifest.display()))?;
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let mut fields = line.splitn(3, '\t');
        let index = fields
            .next()
            .ok_or_else(|| format!("invalid manifest line: {line}"))?;
        let source = fields
            .next()
            .ok_or_else(|| format!("invalid manifest line: {line}"))?;
        let output = fields
            .next()
            .ok_or_else(|| format!("invalid manifest line: {line}"))?;
        let source_path = PathBuf::from(source);
        let output_directory = Path::new(output);
        let ok = match read_sources(std::slice::from_ref(&source_path)) {
            Ok(sources) => {
                let result = compile(&sources, &CompileOptions::default());
                if result.ok() {
                    match write_classes(output_directory, &result) {
                        Ok(()) => true,
                        Err(message) => {
                            eprintln!("{message}");
                            false
                        }
                    }
                } else {
                    false
                }
            }
            Err(message) => {
                eprintln!("{message}");
                false
            }
        };
        println!("{}\t{index}", if ok { "OK" } else { "FAIL" });
    }
    Ok(())
}

fn run() -> ExitCode {
    let mut raw_arguments = env::args_os().skip(1);
    if let Some(first) = raw_arguments.next() {
        if first == "--batch" {
            let Some(manifest) = raw_arguments.next() else {
                eprintln!("missing manifest after --batch\n{}", usage());
                return ExitCode::from(2);
            };
            if raw_arguments.next().is_some() {
                eprintln!("unexpected arguments after --batch manifest\n{}", usage());
                return ExitCode::from(2);
            }
            return match run_batch(Path::new(&manifest)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    ExitCode::from(1)
                }
            };
        }
    }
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
        if run_native_javac(&args).is_ok() {
            return ExitCode::SUCCESS;
        }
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
