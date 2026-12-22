use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::build::Project;
use crate::lockfile::LockedPackage;

pub(super) fn package_id(name: &str, version: &str, source: Option<&str>, root: &Path) -> String {
    match source {
        Some(source) => format!("{source}#{name}@{version}"),
        None => format!("path+file://{}#{name}@{version}", root.display()),
    }
}

pub(super) fn dependency_json(
    key: &str,
    kind: Option<&str>,
    optional: bool,
    features: &[String],
    uses_default_features: bool,
) -> Value {
    let (group, artifact) = key
        .split_once(':')
        .map_or((key, key), |(group, artifact)| (group, artifact));
    dependency_json_full(
        &format!("{group}:{artifact}"),
        "*",
        kind,
        optional,
        features,
        uses_default_features,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dependency_json_full(
    name: &str,
    req: &str,
    kind: Option<&str>,
    optional: bool,
    features: &[String],
    uses_default_features: bool,
) -> Value {
    json!({
        "name": name,
        "req": req,
        "kind": kind,
        "rename": null,
        "optional": optional,
        "uses_default_features": uses_default_features,
        "features": features,
        "target": null,
        "registry": null,
    })
}

pub(super) fn member_package_json(
    member: &Project,
    id: &str,
    root_dependencies: &[Value],
    features: &BTreeMap<String, Vec<String>>,
) -> Value {
    let package = &member.manifest.package;
    json!({
        "name": package.name,
        "version": package.version,
        "id": id,
        "license": package.license,
        "license_file": null,
        "description": package.description,
        "source": null,
        "dependencies": root_dependencies,
        "targets": [{
            "kind": ["lib"],
            "crate_types": ["lib"],
            "name": member.manifest.lib_name(),
            "src_path": member
                .manifest
                .main_source_roots(&member.root)
                .first()
                .map(|path| path.display().to_string()),
            "edition": package.edition,
            "doc": true,
            "doctest": false,
            "test": true,
        }],
        "features": features,
        "manifest_path": member.manifest_path.display().to_string(),
        "metadata": null,
        "publish": package.publish,
        "authors": package.authors,
        "categories": package.categories,
        "keywords": package.keywords,
        "readme": package.readme,
        "repository": package.repository,
        "homepage": package.homepage,
        "documentation": package.documentation,
        "edition": package.edition,
        "links": null,
        "default_run": null,
        "rust_version": null,
    })
}

pub(super) fn node_json(
    id: &str,
    dependencies: &[String],
    id_by_name: &BTreeMap<String, String>,
    features: &[String],
) -> Value {
    let dep_ids: Vec<String> = dependencies
        .iter()
        .filter_map(|dependency| id_by_name.get(dependency).cloned())
        .collect();
    let deps: Vec<Value> = dependencies
        .iter()
        .filter_map(|dependency| {
            let dep_id = id_by_name.get(dependency)?;
            Some(json!({
                "name": dependency,
                "pkg": dep_id,
                "dep_kinds": [{"kind": null, "target": null}],
            }))
        })
        .collect();
    json!({
        "id": id,
        "dependencies": dep_ids,
        "deps": deps,
        "features": features,
    })
}

pub(super) fn external_package_json(package: &LockedPackage, id: &str) -> Value {
    json!({
        "name": package.name,
        "version": package.version,
        "id": id,
        "license": null,
        "license_file": null,
        "description": null,
        "source": package.source,
        "dependencies": package.dependencies.iter().map(|dependency| dependency_json(dependency, None, false, &[], false)).collect::<Vec<_>>(),
        "targets": [],
        "features": {},
        "manifest_path": null,
        "metadata": null,
        "publish": null,
        "authors": [],
        "categories": [],
        "keywords": [],
        "readme": null,
        "repository": null,
        "homepage": null,
        "documentation": null,
        "edition": null,
        "links": null,
        "default_run": null,
        "rust_version": null,
        "checksum": package.checksum,
    })
}
