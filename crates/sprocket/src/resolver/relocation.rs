use std::collections::HashSet;

use anyhow::{Result, bail};

use super::Resolver;

impl Resolver {
    pub(super) fn canonicalize(
        &mut self,
        group: &str,
        artifact: &str,
        version: &str,
    ) -> Result<(String, String, String)> {
        let original = (group.to_owned(), artifact.to_owned(), version.to_owned());
        let mut current = original.clone();
        let mut seen = HashSet::new();
        loop {
            if !seen.insert(current.clone()) {
                bail!(
                    "cyclic POM relocation detected at {}:{}:{}",
                    current.0,
                    current.1,
                    current.2
                );
            }
            let effective = self.load_effective(&current.0, &current.1, &current.2)?;
            if let Some((new_group, new_artifact, new_version)) = &effective.relocation {
                if (new_group, new_artifact, new_version) != (&current.0, &current.1, &current.2) {
                    current = (new_group.clone(), new_artifact.clone(), new_version.clone());
                    continue;
                }
            }
            let original_ga = format!("{}:{}", original.0, original.1);
            let current_ga = format!("{}:{}", current.0, current.1);
            if original_ga != current_ga {
                self.relocations.insert(original_ga, current_ga);
            }
            return Ok(current);
        }
    }
}
