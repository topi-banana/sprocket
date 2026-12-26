mod archive;
mod context;
mod download;
mod host;
mod output;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Result, anyhow};
use rhai::{Dynamic, Engine, EvalAltResult, Position};

use crate::build_script::engine::{BuildScriptEngine, BuildScriptRequest};
use crate::build_script::output::BuildScriptOutput;

type RhaiResult<T> = std::result::Result<T, Box<EvalAltResult>>;

pub(crate) struct RhaiBuildScriptEngine;

impl BuildScriptEngine for RhaiBuildScriptEngine {
    fn language(&self) -> &'static str {
        "rhai"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["rhai"]
    }

    fn run(&self, request: &BuildScriptRequest<'_>) -> Result<BuildScriptOutput> {
        let output = Arc::new(Mutex::new(BuildScriptOutput::default()));
        let mut engine = Engine::new();
        let ui = request.ui;
        engine.on_print(move |message| ui.verbose(message));

        context::register_context(&mut engine, request);
        output::register_output_functions(&mut engine, Arc::clone(&output));
        host::register_host_functions(&mut engine, request);

        engine
            .run_file(request.script_path.into())
            .map_err(|error| anyhow!("{error}"))?;

        let output = output
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(output)
    }
}

#[allow(clippy::unnecessary_box_returns)]
fn runtime_error(message: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(message.into()),
        Position::NONE,
    ))
}

fn resolve_path(root: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}
