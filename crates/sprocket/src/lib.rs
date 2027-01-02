//! Sprocket is a Cargo-like package manager and build tool for Java and Maven.
//!
//! The crate exposes the command-line entry point through [`run`]. Projects are
//! described by a `Sprocket.toml` manifest and locked with a `Sprocket.lock`
//! file, just like Cargo. Builds shell out to the native `javac` tool.

mod build;
mod build_script;
mod classpath;
mod commands;
mod features;
mod jdk;
mod lint_config;
mod lockfile;
mod manifest;
mod paths;
mod pom;
mod repository;
mod resolver;
mod test_runner;
mod ui;
mod version;
mod workspace;

/// Run the Sprocket command-line interface and return the process exit code.
#[must_use]
#[inline]
pub fn run() -> i32 {
    commands::run()
}
