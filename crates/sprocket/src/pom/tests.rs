use std::collections::BTreeMap;

use anyhow::{Result, bail};

use crate::manifest::Exclusion;

use super::effective::build_effective;
use super::model::{EffectivePom, ManagedEntry, MavenScope, RawPom};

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
