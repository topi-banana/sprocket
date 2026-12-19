use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use super::model::{ParentRef, RawDependency, RawExclusion, RawPom, RawRelocation};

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
            .map(parse_dependencies)
            .unwrap_or_default();

        let dependencies = child(root, "dependencies")
            .map(parse_dependencies)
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
