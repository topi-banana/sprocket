use rhai::{Dynamic, Engine};

use crate::build_script::engine::BuildScriptRequest;

pub(super) fn register_context(engine: &mut Engine, request: &BuildScriptRequest<'_>) {
    let project_dir = request.project_root.to_string_lossy().into_owned();
    engine.register_fn("project_dir", move || project_dir.clone());

    let out_dir = request.out_dir.to_string_lossy().into_owned();
    engine.register_fn("out_dir", move || out_dir.clone());

    let cache_dir = request.cache_dir.to_string_lossy().into_owned();
    engine.register_fn("cache_dir", move || cache_dir.clone());

    let package_name = request.package_name.to_owned();
    engine.register_fn("package_name", move || package_name.clone());

    let package_version = request.package_version.to_owned();
    engine.register_fn("package_version", move || package_version.clone());

    let profile = request.profile.to_owned();
    engine.register_fn("profile", move || profile.clone());

    let features = request.features.to_vec();
    let features_list = features.clone();
    engine.register_fn("features", move || -> rhai::Array {
        features_list
            .iter()
            .map(|feature| Dynamic::from(feature.clone()))
            .collect()
    });

    let features_alias = features.clone();
    engine.register_fn("enabled_features", move || -> rhai::Array {
        features_alias
            .iter()
            .map(|feature| Dynamic::from(feature.clone()))
            .collect()
    });

    let features_contains = features.clone();
    engine.register_fn("has_feature", move |name: &str| {
        features_contains.iter().any(|feature| feature == name)
    });

    let features_enabled = features.clone();
    engine.register_fn("feature_enabled", move |name: &str| {
        features_enabled.iter().any(|feature| feature == name)
    });

    let features_enabled_alias = features;
    engine.register_fn("is_feature_enabled", move |name: &str| {
        features_enabled_alias.iter().any(|feature| feature == name)
    });

    let offline = request.offline;
    engine.register_fn("offline", move || offline);
}
