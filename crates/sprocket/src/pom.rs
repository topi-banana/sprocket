use std::collections::{BTreeMap, HashSet};

use anyhow::{Context, Result, bail};

use crate::manifest::Exclusion;

#[derive(Debug, Clone, Default)]
pub(crate) struct RawPom {
    pub(crate) group_id: Option<String>,
    pub(crate) artifact_id: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) packaging: Option<String>,
    pub(crate) parent: Option<ParentRef>,
    pub(crate) properties: BTreeMap<String, String>,
    pub(crate) dependency_management: Vec<RawDependency>,
    pub(crate) dependencies: Vec<RawDependency>,
    pub(crate) relocation: Option<RawRelocation>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParentRef {
    pub(crate) group_id: String,
    pub(crate) artifact_id: String,
    pub(crate) version: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RawDependency {
    pub(crate) group_id: Option<String>,
    pub(crate) artifact_id: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) scope: Option<String>,
    pub(crate) kind: Option<String>,
    pub(crate) classifier: Option<String>,
    pub(crate) optional: Option<String>,
    pub(crate) exclusions: Vec<RawExclusion>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RawExclusion {
    pub(crate) group_id: Option<String>,
    pub(crate) artifact_id: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct RawRelocation {
    pub(crate) group_id: Option<String>,
    pub(crate) artifact_id: Option<String>,
    pub(crate) version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MavenScope {
    Compile,
    Runtime,
    Test,
    Provided,
    System,
    Import,
}

impl MavenScope {
    pub(crate) fn parse(raw: Option<&str>) -> Self {
        match raw
            .map_or("compile", str::trim)
            .to_ascii_lowercase()
            .as_str()
        {
            "runtime" => Self::Runtime,
            "test" => Self::Test,
            "provided" => Self::Provided,
            "system" => Self::System,
            "import" => Self::Import,
            _ => Self::Compile,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Dependency {
    pub(crate) group_id: String,
    pub(crate) artifact_id: String,
    pub(crate) version: String,
    pub(crate) scope: MavenScope,
    pub(crate) kind: String,
    pub(crate) classifier: Option<String>,
    pub(crate) optional: bool,
    pub(crate) exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ManagedEntry {
    pub(crate) version: Option<String>,
    pub(crate) scope: Option<MavenScope>,
    pub(crate) kind: Option<String>,
    pub(crate) classifier: Option<String>,
    pub(crate) optional: bool,
    pub(crate) exclusions: Vec<Exclusion>,
}

#[derive(Debug, Clone)]
pub(crate) struct EffectivePom {
    pub(crate) group_id: String,
    pub(crate) artifact_id: String,
    pub(crate) version: String,
    pub(crate) packaging: String,
    pub(crate) properties: BTreeMap<String, String>,
    pub(crate) managed: BTreeMap<(String, String), ManagedEntry>,
    pub(crate) dependencies: Vec<Dependency>,
    pub(crate) relocation: Option<(String, String, String)>,
}

impl RawPom {
    pub(crate) fn parse(xml: &str) -> Result<Self> {
        let document = roxmltree::Document::parse(xml).context("invalid POM XML")?;
        let root = document.root_element();
        if root.tag_name().name() != "project" {
            bail!(
                "POM root element is `{}`, expected `project`",
                root.tag_name().name()
            );
        }

        let parent = child(root, "parent")
            .map(|node| -> Result<ParentRef> {
                let group_id =
                    child_text(node, "groupId").context("parent POM is missing groupId")?;
                let artifact_id =
                    child_text(node, "artifactId").context("parent POM is missing artifactId")?;
                let version =
                    child_text(node, "version").context("parent POM is missing version")?;
                Ok(ParentRef {
                    group_id,
                    artifact_id,
                    version,
                })
            })
            .transpose()?;

        let mut properties = BTreeMap::new();
        if let Some(props_node) = child(root, "properties") {
            for prop in props_node.children().filter(roxmltree::Node::is_element) {
                let value = prop.text().unwrap_or_default().trim().to_owned();
                properties.insert(prop.tag_name().name().to_owned(), value);
            }
        }

        let dependency_management = child(root, "dependencyManagement")
            .and_then(|node| child(node, "dependencies"))
            .map(|node| parse_dependencies(node))
            .unwrap_or_default();

        let dependencies = child(root, "dependencies")
            .map(|node| parse_dependencies(node))
            .unwrap_or_default();

        let relocation = child(root, "distributionManagement")
            .and_then(|node| child(node, "relocation"))
            .map(|node| RawRelocation {
                group_id: child_text(node, "groupId"),
                artifact_id: child_text(node, "artifactId"),
                version: child_text(node, "version"),
            });

        Ok(Self {
            group_id: child_text(root, "groupId"),
            artifact_id: child_text(root, "artifactId"),
            version: child_text(root, "version"),
            packaging: child_text(root, "packaging"),
            parent,
            properties,
            dependency_management,
            dependencies,
            relocation,
        })
    }
}

fn parse_dependencies(node: roxmltree::Node<'_, '_>) -> Vec<RawDependency> {
    let mut dependencies = Vec::new();
    for dep in node
        .children()
        .filter(|child| child.is_element() && child.tag_name().name() == "dependency")
    {
        let mut exclusions = Vec::new();
        if let Some(exclusions_node) = child(dep, "exclusions") {
            for exclusion in exclusions_node
                .children()
                .filter(|child| child.is_element() && child.tag_name().name() == "exclusion")
            {
                exclusions.push(RawExclusion {
                    group_id: child_text(exclusion, "groupId"),
                    artifact_id: child_text(exclusion, "artifactId"),
                });
            }
        }
        dependencies.push(RawDependency {
            group_id: child_text(dep, "groupId"),
            artifact_id: child_text(dep, "artifactId"),
            version: child_text(dep, "version"),
            scope: child_text(dep, "scope"),
            kind: child_text(dep, "type"),
            classifier: child_text(dep, "classifier"),
            optional: child_text(dep, "optional"),
            exclusions,
        });
    }
    dependencies
}

fn child<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'input>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

fn child_text(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    child(node, name)
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

pub(crate) fn interpolate(input: &str, properties: &BTreeMap<String, String>) -> String {
    let mut current = input.to_owned();
    for _ in 0..20 {
        if !current.contains("${") {
            break;
        }
        let mut result = String::with_capacity(current.len());
        let mut rest = current.as_str();
        let mut changed = false;
        while let Some(start) = rest.find("${") {
            result.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            if let Some(end) = after.find('}') {
                let key = &after[..end];
                if let Some(value) = properties.get(key) {
                    result.push_str(value);
                    changed = true;
                } else {
                    result.push_str("${");
                    result.push_str(key);
                    result.push('}');
                }
                rest = &after[end + 1..];
            } else {
                result.push_str(&rest[start..]);
                rest = "";
            }
        }
        result.push_str(rest);
        if !changed || result == current {
            return result;
        }
        current = result;
    }
    current
}

#[allow(clippy::too_many_lines)]
pub(crate) fn build_effective(
    raw: &RawPom,
    parent: Option<&EffectivePom>,
    load_bom: &mut dyn FnMut(&str, &str, &str) -> Result<EffectivePom>,
) -> Result<EffectivePom> {
    if raw.artifact_id.is_none() {
        bail!("POM is missing artifactId");
    }

    let mut properties = BTreeMap::new();
    if let Some(parent) = parent {
        properties.extend(parent.properties.clone());
    }
    properties.extend(raw.properties.clone());

    let parent_group = parent
        .map(|pom| pom.group_id.clone())
        .or_else(|| raw.parent.as_ref().map(|parent| parent.group_id.clone()));
    let parent_artifact = parent
        .map(|pom| pom.artifact_id.clone())
        .or_else(|| raw.parent.as_ref().map(|parent| parent.artifact_id.clone()));
    let parent_version = parent
        .map(|pom| pom.version.clone())
        .or_else(|| raw.parent.as_ref().map(|parent| parent.version.clone()));

    let mut group_id = raw
        .group_id
        .clone()
        .or_else(|| parent.map(|pom| pom.group_id.clone()))
        .unwrap_or_default();
    let mut artifact_id = raw.artifact_id.clone().unwrap_or_default();
    let mut version = raw
        .version
        .clone()
        .or_else(|| parent.map(|pom| pom.version.clone()))
        .unwrap_or_default();
    let mut packaging = raw.packaging.clone().unwrap_or_else(|| "jar".to_owned());

    let mut final_props = properties.clone();
    for _ in 0..30 {
        let lookup = build_lookup(
            &properties,
            &group_id,
            &artifact_id,
            &version,
            &packaging,
            parent_group.as_deref(),
            parent_artifact.as_deref(),
            parent_version.as_deref(),
        );
        let new_group = interpolate(raw.group_id.as_deref().unwrap_or(&group_id), &lookup);
        let new_group = if raw.group_id.is_none() {
            parent.map_or(new_group, |pom| pom.group_id.clone())
        } else {
            new_group
        };
        let new_artifact = interpolate(raw.artifact_id.as_deref().unwrap_or(&artifact_id), &lookup);
        let new_version = if let Some(raw_version) = &raw.version {
            interpolate(raw_version, &lookup)
        } else {
            parent.map_or_else(|| interpolate(&version, &lookup), |pom| pom.version.clone())
        };
        let new_packaging = interpolate(&packaging, &lookup);

        let mut changed = false;
        let mut updates = Vec::with_capacity(properties.len());
        for (key, value) in &properties {
            if key.starts_with("project.")
                || key.starts_with("pom.")
                || key == "groupId"
                || key == "artifactId"
                || key == "version"
                || key.starts_with("parent.")
            {
                continue;
            }
            let new_value = interpolate(value, &lookup);
            if &new_value != value {
                updates.push((key.clone(), new_value));
            }
        }
        for (key, value) in updates {
            if properties.get(&key) != Some(&value) {
                properties.insert(key, value);
                changed = true;
            }
        }
        if new_group != group_id {
            group_id = new_group;
            changed = true;
        }
        if new_artifact != artifact_id {
            artifact_id = new_artifact;
            changed = true;
        }
        if new_version != version {
            version = new_version;
            changed = true;
        }
        if new_packaging != packaging {
            packaging = new_packaging;
            changed = true;
        }
        final_props = build_lookup(
            &properties,
            &group_id,
            &artifact_id,
            &version,
            &packaging,
            parent_group.as_deref(),
            parent_artifact.as_deref(),
            parent_version.as_deref(),
        );
        if !changed {
            break;
        }
    }

    if group_id.is_empty() || artifact_id.is_empty() {
        bail!("POM is missing groupId or artifactId");
    }
    if version.contains("${") {
        bail!(
            "could not resolve version property in POM for {group_id}:{artifact_id}: `{version}`"
        );
    }

    let managed = build_managed(raw, parent, &final_props, load_bom)?;
    let mut dependencies = Vec::new();
    if let Some(parent) = parent {
        for dependency in &parent.dependencies {
            let mut dependency = dependency.clone();
            if let Some(entry) =
                managed.get(&(dependency.group_id.clone(), dependency.artifact_id.clone()))
            {
                if let Some(version) = &entry.version {
                    dependency.version.clone_from(version);
                }
            }
            dependencies.push(dependency);
        }
    }
    for raw_dependency in &raw.dependencies {
        if let Some(dependency) = build_dependency(raw_dependency, &final_props, &managed) {
            dependencies.push(dependency);
        }
    }

    let relocation = raw.relocation.as_ref().map(|relocation| {
        let new_group = interpolate(
            relocation.group_id.as_deref().unwrap_or(&group_id),
            &final_props,
        );
        let new_artifact = interpolate(
            relocation.artifact_id.as_deref().unwrap_or(&artifact_id),
            &final_props,
        );
        let new_version = interpolate(
            relocation.version.as_deref().unwrap_or(&version),
            &final_props,
        );
        (new_group, new_artifact, new_version)
    });

    Ok(EffectivePom {
        group_id,
        artifact_id,
        version,
        packaging,
        properties: final_props,
        managed,
        dependencies,
        relocation,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_lookup(
    properties: &BTreeMap<String, String>,
    group_id: &str,
    artifact_id: &str,
    version: &str,
    packaging: &str,
    parent_group: Option<&str>,
    parent_artifact: Option<&str>,
    parent_version: Option<&str>,
) -> BTreeMap<String, String> {
    let mut lookup = properties.clone();
    lookup.insert("project.groupId".to_owned(), group_id.to_owned());
    lookup.insert("pom.groupId".to_owned(), group_id.to_owned());
    lookup.insert("groupId".to_owned(), group_id.to_owned());
    lookup.insert("project.artifactId".to_owned(), artifact_id.to_owned());
    lookup.insert("pom.artifactId".to_owned(), artifact_id.to_owned());
    lookup.insert("artifactId".to_owned(), artifact_id.to_owned());
    lookup.insert("project.version".to_owned(), version.to_owned());
    lookup.insert("pom.version".to_owned(), version.to_owned());
    lookup.insert("version".to_owned(), version.to_owned());
    lookup.insert("project.packaging".to_owned(), packaging.to_owned());
    if let Some(parent_group) = parent_group {
        lookup.insert("project.parent.groupId".to_owned(), parent_group.to_owned());
        lookup.insert("parent.groupId".to_owned(), parent_group.to_owned());
    }
    if let Some(parent_artifact) = parent_artifact {
        lookup.insert(
            "project.parent.artifactId".to_owned(),
            parent_artifact.to_owned(),
        );
        lookup.insert("parent.artifactId".to_owned(), parent_artifact.to_owned());
    }
    if let Some(parent_version) = parent_version {
        lookup.insert(
            "project.parent.version".to_owned(),
            parent_version.to_owned(),
        );
        lookup.insert("parent.version".to_owned(), parent_version.to_owned());
    }
    lookup
}

fn build_managed(
    raw: &RawPom,
    parent: Option<&EffectivePom>,
    properties: &BTreeMap<String, String>,
    load_bom: &mut dyn FnMut(&str, &str, &str) -> Result<EffectivePom>,
) -> Result<BTreeMap<(String, String), ManagedEntry>> {
    let mut imports: BTreeMap<(String, String), ManagedEntry> = BTreeMap::new();
    let mut explicit: BTreeMap<(String, String), ManagedEntry> = BTreeMap::new();

    for raw_dependency in &raw.dependency_management {
        let group_id = interpolate(
            raw_dependency.group_id.as_deref().unwrap_or_default(),
            properties,
        );
        let artifact_id = interpolate(
            raw_dependency.artifact_id.as_deref().unwrap_or_default(),
            properties,
        );
        if group_id.is_empty() || artifact_id.is_empty() {
            continue;
        }
        let kind = raw_dependency
            .kind
            .as_deref()
            .map(|value| interpolate(value, properties))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "jar".to_owned());
        let scope = MavenScope::parse(
            raw_dependency
                .scope
                .as_deref()
                .map(|value| interpolate(value, properties))
                .as_deref(),
        );
        if scope == MavenScope::Import && kind == "pom" {
            let Some(version) = raw_dependency
                .version
                .as_deref()
                .map(|value| interpolate(value, properties))
                .filter(|value| !value.is_empty())
            else {
                bail!("imported BOM {group_id}:{artifact_id} is missing a version");
            };
            let bom = load_bom(&group_id, &artifact_id, &version).with_context(|| {
                format!("failed to load imported BOM {group_id}:{artifact_id}:{version}")
            })?;
            for (key, entry) in &bom.managed {
                imports.entry(key.clone()).or_insert_with(|| entry.clone());
            }
            continue;
        }
        let entry = managed_entry(
            raw_dependency,
            properties,
            &group_id,
            &artifact_id,
            scope,
            &kind,
        );
        explicit.insert((group_id, artifact_id), entry);
    }

    let mut managed = BTreeMap::new();
    if let Some(parent) = parent {
        managed.extend(parent.managed.clone());
    }
    managed.extend(imports);
    managed.extend(explicit);
    Ok(managed)
}

fn managed_entry(
    raw: &RawDependency,
    properties: &BTreeMap<String, String>,
    group_id: &str,
    artifact_id: &str,
    scope: MavenScope,
    kind: &str,
) -> ManagedEntry {
    let version = raw
        .version
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty());
    let classifier = raw
        .classifier
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty());
    let exclusions = normalize_exclusions(&raw.exclusions, properties);
    ManagedEntry {
        version,
        scope: raw.scope.as_ref().map(|_| scope),
        kind: Some(kind.to_owned()),
        classifier,
        optional: parse_optional(raw.optional.as_deref()),
        exclusions: exclusions
            .into_iter()
            .filter(|_| !group_id.is_empty() && !artifact_id.is_empty())
            .collect(),
    }
}

fn build_dependency(
    raw: &RawDependency,
    properties: &BTreeMap<String, String>,
    managed: &BTreeMap<(String, String), ManagedEntry>,
) -> Option<Dependency> {
    let group_id = interpolate(raw.group_id.as_deref().unwrap_or_default(), properties);
    let artifact_id = interpolate(raw.artifact_id.as_deref().unwrap_or_default(), properties);
    if group_id.is_empty() || artifact_id.is_empty() {
        return None;
    }
    let managed_entry = managed.get(&(group_id.clone(), artifact_id.clone()));
    let version = raw
        .version
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty())
        .or_else(|| managed_entry.and_then(|entry| entry.version.clone()));
    let version = version?;
    let raw_scope = raw
        .scope
        .as_deref()
        .map(|value| interpolate(value, properties));
    let scope = match raw_scope.as_deref() {
        Some(value) if !value.is_empty() => MavenScope::parse(Some(value)),
        _ => managed_entry
            .and_then(|entry| entry.scope)
            .unwrap_or(MavenScope::Compile),
    };
    if scope == MavenScope::Import {
        return None;
    }
    let kind = raw
        .kind
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty())
        .or_else(|| managed_entry.and_then(|entry| entry.kind.clone()))
        .unwrap_or_else(|| "jar".to_owned());
    let classifier = raw
        .classifier
        .as_deref()
        .map(|value| interpolate(value, properties))
        .filter(|value| !value.is_empty())
        .or_else(|| managed_entry.and_then(|entry| entry.classifier.clone()));
    let mut exclusions = normalize_exclusions(&raw.exclusions, properties);
    if let Some(entry) = managed_entry {
        exclusions.extend(entry.exclusions.clone());
    }
    let mut seen = HashSet::new();
    exclusions.retain(|exclusion| seen.insert(exclusion.clone()));

    let optional = parse_optional(raw.optional.as_deref())
        || managed_entry.is_some_and(|entry| entry.optional);

    Some(Dependency {
        group_id,
        artifact_id,
        version,
        scope,
        kind,
        classifier,
        optional,
        exclusions,
    })
}

fn parse_optional(raw: Option<&str>) -> bool {
    raw.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1"))
}

fn normalize_exclusions(
    raw: &[RawExclusion],
    properties: &BTreeMap<String, String>,
) -> Vec<Exclusion> {
    raw.iter()
        .map(|exclusion| {
            let group = exclusion
                .group_id
                .as_deref()
                .map(|value| interpolate(value, properties))
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "*".to_owned());
            let artifact = exclusion
                .artifact_id
                .as_deref()
                .map(|value| interpolate(value, properties))
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "*".to_owned());
            Exclusion { group, artifact }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_managed_bom() -> EffectivePom {
        let mut managed = BTreeMap::new();
        managed.insert(
            ("org.example".to_owned(), "child".to_owned()),
            ManagedEntry {
                version: Some("2.5.0".to_owned()),
                scope: Some(MavenScope::Runtime),
                kind: Some("jar".to_owned()),
                classifier: None,
                optional: false,
                exclusions: vec![Exclusion {
                    group: "org.skip".to_owned(),
                    artifact: "*".to_owned(),
                }],
            },
        );
        EffectivePom {
            group_id: "org.example".to_owned(),
            artifact_id: "bom".to_owned(),
            version: "1.0.0".to_owned(),
            packaging: "pom".to_owned(),
            properties: BTreeMap::new(),
            managed,
            dependencies: Vec::new(),
            relocation: None,
        }
    }

    #[test]
    fn parses_pom_and_resolves_properties_management_and_exclusions() {
        let xml = r"
<project>
  <modelVersion>4.0.0</modelVersion>
  <groupId>org.example</groupId>
  <artifactId>parent</artifactId>
  <version>1.0.0</version>
  <packaging>bundle</packaging>
  <properties>
    <lib.version>${project.version}.1</lib.version>
  </properties>
  <dependencyManagement>
    <dependencies>
      <dependency>
        <groupId>org.bom</groupId>
        <artifactId>platform</artifactId>
        <version>9.0.0</version>
        <type>pom</type>
        <scope>import</scope>
      </dependency>
    </dependencies>
  </dependencyManagement>
  <dependencies>
    <dependency>
      <groupId>org.example</groupId>
      <artifactId>child</artifactId>
    </dependency>
    <dependency>
      <groupId>org.example</groupId>
      <artifactId>direct</artifactId>
      <version>${lib.version}</version>
      <exclusions>
        <exclusion>
          <groupId>org.bad</groupId>
          <artifactId>thing</artifactId>
        </exclusion>
      </exclusions>
    </dependency>
    <dependency>
      <groupId>org.example</groupId>
      <artifactId>optional</artifactId>
      <version>1.0</version>
      <optional>true</optional>
    </dependency>
  </dependencies>
</project>
";
        let raw = RawPom::parse(xml).unwrap();
        let mut load_bom = |group: &str, artifact: &str, version: &str| {
            assert_eq!((group, artifact, version), ("org.bom", "platform", "9.0.0"));
            Ok(sample_managed_bom())
        };
        let effective = build_effective(&raw, None, &mut load_bom).unwrap();
        assert_eq!(effective.group_id, "org.example");
        assert_eq!(effective.artifact_id, "parent");
        assert_eq!(effective.version, "1.0.0");
        assert_eq!(effective.packaging, "bundle");
        assert_eq!(effective.dependencies.len(), 3);
        let child = &effective.dependencies[0];
        assert_eq!(child.version, "2.5.0");
        assert_eq!(child.scope, MavenScope::Runtime);
        assert!(
            child
                .exclusions
                .iter()
                .any(|exclusion| exclusion.matches("org.skip", "anything"))
        );
        let direct = &effective.dependencies[1];
        assert_eq!(direct.version, "1.0.0.1");
        assert!(
            direct
                .exclusions
                .iter()
                .any(|exclusion| exclusion.matches("org.bad", "thing"))
        );
        assert!(effective.dependencies[2].optional);
    }

    #[test]
    fn parses_relocation_and_interpolates() {
        let xml = r"
<project>
  <groupId>old.group</groupId>
  <artifactId>old-artifact</artifactId>
  <version>2.0.2</version>
  <distributionManagement>
    <relocation>
      <groupId>new.group</groupId>
      <artifactId>new-artifact</artifactId>
      <version>1.0.b2</version>
    </relocation>
  </distributionManagement>
</project>
";
        let raw = RawPom::parse(xml).unwrap();
        let mut load_bom =
            |_: &str, _: &str, _: &str| -> Result<EffectivePom> { bail!("no BOM expected") };
        let effective = build_effective(&raw, None, &mut load_bom).unwrap();
        assert_eq!(
            effective.relocation,
            Some((
                "new.group".to_owned(),
                "new-artifact".to_owned(),
                "1.0.b2".to_owned()
            ))
        );
    }
}
