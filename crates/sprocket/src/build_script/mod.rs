mod cache;
mod engine;
mod normalize;
mod output;
mod rhai_engine;
mod runner;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use engine::BuildScriptEngine;
use rhai_engine::RhaiBuildScriptEngine;

pub(crate) use output::BuildScriptOutput;
pub(crate) use runner::run_build_script;

const STATE_VERSION: u32 = 2;
const OUT_DIR_NAME: &str = "out";
const STATE_FILE_NAME: &str = "state.json";
const BUILD_SCRIPT_DIR_NAME: &str = "build-script";

static RHAI_ENGINE: RhaiBuildScriptEngine = RhaiBuildScriptEngine;
static ENGINES: [&dyn BuildScriptEngine; 1] = [&RHAI_ENGINE];

#[derive(Debug, Clone)]
pub(crate) struct BuildScriptResult {
    pub(crate) output: BuildScriptOutput,
    pub(crate) fingerprint: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct BuildScriptState {
    version: u32,
    script_hash: String,
    context_key: String,
    input_hashes: Vec<(PathBuf, String)>,
    output: BuildScriptOutput,
}
