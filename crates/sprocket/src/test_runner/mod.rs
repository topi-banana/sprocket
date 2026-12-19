mod discover;
mod execute;
mod fingerprint;
mod junit4;
mod junit4_runner;
mod junit5;
mod junit5_runner;
mod prepare;
mod process;

use std::path::PathBuf;

pub(crate) use execute::execute_tests;
pub(crate) use prepare::prepare_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TestFramework {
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
