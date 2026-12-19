use std::collections::BTreeMap;

use anyhow::{Result, anyhow, bail};

use crate::pom::EffectivePom;
use crate::version::compare_versions;

use super::traversal::collect_constraints;
use super::{DirectRequirement, Resolver};

impl Resolver {
    #[allow(clippy::too_many_lines)]
    pub(super) fn resolve_fixed_point(
        &mut self,
        direct: &mut [DirectRequirement],
    ) -> Result<(BTreeMap<String, String>, BTreeMap<String, EffectivePom>)> {
        self.prepare_direct(direct)?;
        let forced = collect_forced(direct);

        let mut selected: BTreeMap<String, String> = BTreeMap::new();
        let mut converged = false;
        for _iteration in 0..128 {
            let constraints = collect_constraints(self, direct, &forced, &selected)?;
            let new_selected = select_versions(&constraints, &forced)?;
            if new_selected == selected {
                converged = true;
                break;
            }
            selected = new_selected;
        }
        if !converged {
            bail!("dependency resolution did not converge after 128 iterations");
        }

        let mut poms = BTreeMap::new();
        for (ga, version) in &selected {
            let (group, artifact) = ga
                .split_once(':')
                .ok_or_else(|| anyhow!("invalid dependency key `{ga}`"))?;
            let effective = self.load_effective(group, artifact, version)?;
            poms.insert(ga.clone(), (*effective).clone());
        }

        Ok((selected, poms))
    }

    fn prepare_direct(&mut self, direct: &mut [DirectRequirement]) -> Result<()> {
        for requirement in direct.iter_mut() {
            requirement.version = self.resolve_requirement(
                &requirement.group,
                &requirement.artifact,
                &requirement.requirement,
                true,
            )?;
            let (group, artifact, version) = self.canonicalize(
                &requirement.group,
                &requirement.artifact,
                &requirement.version,
            )?;
            requirement.group = group;
            requirement.artifact = artifact;
            requirement.version = version;
        }
        Ok(())
    }
}

fn collect_forced(direct: &[DirectRequirement]) -> BTreeMap<String, String> {
    let mut forced = BTreeMap::new();
    for requirement in direct {
        if requirement.force {
            forced.insert(requirement.ga(), requirement.version.clone());
        }
    }
    forced
}

fn select_versions(
    constraints: &BTreeMap<String, Vec<String>>,
    forced: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut new_selected = BTreeMap::new();
    for (ga, requirements) in constraints {
        let version = if let Some(forced_version) = forced.get(ga) {
            forced_version.clone()
        } else {
            requirements
                .iter()
                .max_by(|left, right| compare_versions(left, right))
                .cloned()
                .ok_or_else(|| anyhow!("no version requirements for `{ga}`"))?
        };
        new_selected.insert(ga.clone(), version);
    }
    for (ga, version) in forced {
        if constraints.contains_key(ga) {
            new_selected.insert(ga.clone(), version.clone());
        }
    }
    Ok(new_selected)
}
