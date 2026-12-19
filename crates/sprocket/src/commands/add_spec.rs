use anyhow::{Result, bail};

use crate::manifest::lookup_alias;

pub(super) fn parse_add_spec(raw: &str) -> Result<(String, String, Option<String>)> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("dependency specification must not be empty");
    }
    let (coordinate, version) = if let Some((coordinate, version)) = raw.rsplit_once('@') {
        let version = version.trim();
        if version.is_empty() {
            bail!("dependency `{raw}` has an empty version");
        }
        (coordinate.trim(), Some(version.to_owned()))
    } else {
        let mut parts = raw.split(':');
        let first = parts.next().unwrap_or_default();
        let second = parts.next();
        let third = parts.next();
        let fourth = parts.next();
        if fourth.is_some() {
            bail!("invalid dependency specification `{raw}`: expected group:artifact[@version]");
        }
        match (second, third) {
            (Some(artifact), Some(version)) if !artifact.is_empty() && !version.is_empty() => (
                raw.rsplit_once(':').map_or(raw, |(coord, _)| coord),
                Some(version.to_owned()),
            ),
            (Some(_), Some(_)) => {
                bail!("invalid dependency specification `{raw}`: expected group:artifact[@version]")
            }
            _ => {
                let _ = first;
                (raw, None)
            }
        }
    };
    let (group, artifact) = if let Some((group, artifact)) = coordinate.split_once(':') {
        let group = group.trim();
        let artifact = artifact.trim();
        if group.is_empty() || artifact.is_empty() {
            bail!("invalid dependency specification `{raw}`: expected group:artifact[@version]");
        }
        (group.to_owned(), artifact.to_owned())
    } else if let Some((group, artifact)) = lookup_alias(coordinate) {
        (group.to_owned(), artifact.to_owned())
    } else {
        (coordinate.to_owned(), coordinate.to_owned())
    };
    if group.contains(['/', '\\', '\0']) || artifact.contains(['/', '\\', '\0']) {
        bail!("invalid dependency specification `{raw}`");
    }
    Ok((group, artifact, version))
}
