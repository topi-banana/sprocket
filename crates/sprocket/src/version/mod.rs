mod compare;
mod requirement;
#[cfg(test)]
mod tests;

pub(crate) use compare::compare_versions;
pub(crate) use requirement::{is_dynamic_requirement, select_version, version_matches};
