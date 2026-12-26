use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use rhai::Engine;

use crate::build_script::output::BuildScriptOutput;

pub(super) fn register_output_functions(
    engine: &mut Engine,
    output: Arc<Mutex<BuildScriptOutput>>,
) {
    let state = Arc::clone(&output);
    engine.register_fn("add_source_dir", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.source_dirs.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("add_resource_dir", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.resource_dirs.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("add_classpath", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.classpath.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("embed_jar", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.embed_jars.push(PathBuf::from(path));
    });

    let state = Arc::clone(&output);
    engine.register_fn("set_manifest_attribute", move |key: &str, value: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.manifest.insert(key.to_owned(), value.to_owned());
    });

    let state = output;
    engine.register_fn("rerun_if_changed", move |path: &str| {
        let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.rerun_if_changed.push(PathBuf::from(path));
    });
}
