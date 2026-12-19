use std::collections::BTreeMap;

use super::Resolver;

impl Resolver {
    pub(super) fn prefetch_junit_launcher(&self, selected: &BTreeMap<String, String>) {
        let has_jupiter = selected
            .keys()
            .any(|name| name.starts_with("org.junit.jupiter:"));
        if !has_jupiter || selected.contains_key("org.junit.platform:junit-platform-launcher") {
            return;
        }
        let platform_version = selected
            .iter()
            .find(|(name, _)| name.starts_with("org.junit.platform:"))
            .map(|(_, version)| version.clone())
            .or_else(|| {
                selected
                    .get("org.junit.jupiter:junit-jupiter-api")
                    .and_then(|version| version.strip_prefix("5."))
                    .map(|rest| format!("1.{rest}"))
            });
        if let Some(version) = platform_version {
            let _ = self.client.ensure_artifact(
                "org.junit.platform",
                "junit-platform-launcher",
                &version,
                None,
                "jar",
                false,
            );
        }
    }
}
