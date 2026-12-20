use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};

use crate::classpath::ClasspathEntry;
use crate::repository::{
    RepositoryClient, artifact_details, is_pom_packaging, packaging_artifact, sha256_file,
};
use crate::resolver::Resolution;

pub(crate) fn materialize_classpath(
    resolution: &Resolution,
    entries: &[ClasspathEntry],
    client: &RepositoryClient,
    show_progress: bool,
    workspace_artifacts: &std::collections::BTreeMap<String, PathBuf>,
) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in entries {
        if let Some(member) = &entry.workspace_member {
            let path = workspace_artifacts
                .get(member)
                .ok_or_else(|| anyhow!("workspace dependency `{member}` has not been built"))?;
            if seen.insert(path.clone()) {
                paths.push(path.clone());
            }
            continue;
        }
        let ga = entry.ga();
        let locked = resolution
            .lockfile
            .find(&ga)
            .ok_or_else(|| anyhow!("package `{ga}` is missing from lock file"))?;
        let Some((extension, classifier)) =
            artifact_details(&entry.kind, entry.classifier.as_deref())
        else {
            continue;
        };
        let file = client
            .ensure_artifact(
                &entry.group,
                &entry.artifact,
                &locked.version,
                classifier.as_deref(),
                &extension,
                show_progress,
            )
            .with_context(|| format!("failed to download artifact `{ga}:{}`", locked.version))?;
        let is_main_artifact = resolution.poms.get(&ga).is_some_and(|pom| {
            if is_pom_packaging(&pom.packaging) {
                locked.checksum.is_some() && extension == "jar" && classifier.is_none()
            } else {
                packaging_artifact(&pom.packaging).is_some_and(|(main_ext, main_classifier)| {
                    main_ext == extension && main_classifier == classifier
                })
            }
        });
        if is_main_artifact {
            if let Some(expected) = &locked.checksum {
                let actual = sha256_file(&file.path)
                    .with_context(|| format!("failed to checksum `{}`", file.path.display()))?;
                if &actual != expected {
                    bail!(
                        "checksum for `{ga}:{}` changed between lock file and downloaded artifact\n  expected: {expected}\n  actual:   {actual}\n\nThe cached artifact may be corrupt; remove `{}` and try again.",
                        locked.version,
                        file.path.display()
                    );
                }
            }
        }
        if seen.insert(file.path.clone()) {
            paths.push(file.path);
        }
    }
    Ok(paths)
}
