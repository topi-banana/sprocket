use std::rc::Rc;

use anyhow::{Context, Result, bail};

use crate::pom::{self, EffectivePom, RawPom};

use super::Resolver;

impl Resolver {
    pub(super) fn load_effective(
        &mut self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<Rc<EffectivePom>> {
        let key = (group.to_owned(), artifact.to_owned(), version.to_owned());
        if let Some(pom) = self.effective_cache.get(&key) {
            return Ok(Rc::clone(pom));
        }
        if self.load_stack.contains(&key) {
            let chain = self
                .load_stack
                .iter()
                .map(|(g, a, v)| format!("{g}:{a}:{v}"))
                .chain(std::iter::once(format!("{group}:{artifact}:{version}")))
                .collect::<Vec<_>>()
                .join(" -> ");
            bail!("cyclic POM reference detected: {chain}");
        }
        self.load_stack.push(key.clone());
        let result = self.load_effective_inner(group, artifact, version);
        self.load_stack.pop();
        let pom = Rc::new(result?);
        self.effective_cache.insert(key, Rc::clone(&pom));
        Ok(pom)
    }

    fn load_effective_inner(
        &mut self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<EffectivePom> {
        let raw = match self
            .client
            .fetch_pom(group, artifact, version)
            .with_context(|| format!("failed to fetch POM for {group}:{artifact}:{version}"))?
        {
            Some(file) => {
                let xml = std::fs::read_to_string(&file.path)
                    .with_context(|| format!("failed to read POM `{}`", file.path.display()))?;
                RawPom::parse(&xml).with_context(|| {
                    format!("failed to parse POM for {group}:{artifact}:{version}")
                })?
            }
            None => RawPom {
                group_id: Some(group.to_owned()),
                artifact_id: Some(artifact.to_owned()),
                version: Some(version.to_owned()),
                packaging: Some("jar".to_owned()),
                ..RawPom::default()
            },
        };

        let parent = if let Some(parent_ref) = &raw.parent {
            let mut properties = raw.properties.clone();
            if let Some(group_id) = &raw.group_id {
                properties.insert("project.groupId".to_owned(), group_id.clone());
            }
            if let Some(artifact_id) = &raw.artifact_id {
                properties.insert("project.artifactId".to_owned(), artifact_id.clone());
            }
            if let Some(version) = &raw.version {
                properties.insert("project.version".to_owned(), version.clone());
            }
            let parent_group = pom::interpolate(&parent_ref.group_id, &properties);
            let parent_artifact = pom::interpolate(&parent_ref.artifact_id, &properties);
            let parent_version = pom::interpolate(&parent_ref.version, &properties);
            Some(
                self.load_effective(&parent_group, &parent_artifact, &parent_version)
                    .with_context(|| {
                        format!(
                            "failed to load parent POM {parent_group}:{parent_artifact}:{parent_version} of {group}:{artifact}:{version}"
                        )
                    })?,
            )
        } else {
            None
        };

        let mut load_bom =
            |bom_group: &str, bom_artifact: &str, bom_version: &str| -> Result<EffectivePom> {
                let pom = self.load_effective(bom_group, bom_artifact, bom_version)?;
                Ok((*pom).clone())
            };
        pom::build_effective(&raw, parent.as_deref(), &mut load_bom).with_context(|| {
            format!("failed to build effective POM for {group}:{artifact}:{version}")
        })
    }
}
