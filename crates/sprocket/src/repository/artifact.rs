pub(crate) fn artifact_details(
    kind: &str,
    classifier: Option<&str>,
) -> Option<(String, Option<String>)> {
    let kind = kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "pom" => None,
        "" | "jar" | "bundle" | "maven-plugin" | "ejb" | "ejb-client" | "jmod"
        | "eclipse-plugin" | "orbit" => Some((
            "jar".to_owned(),
            classifier.filter(|c| !c.is_empty()).map(str::to_owned),
        )),
        "test-jar" => Some((
            "jar".to_owned(),
            Some(
                classifier
                    .filter(|c| !c.is_empty())
                    .unwrap_or("tests")
                    .to_owned(),
            ),
        )),
        "war" => Some((
            "war".to_owned(),
            classifier.filter(|c| !c.is_empty()).map(str::to_owned),
        )),
        other => Some((
            other.to_owned(),
            classifier.filter(|c| !c.is_empty()).map(str::to_owned),
        )),
    }
}

pub(crate) fn packaging_artifact(packaging: &str) -> Option<(String, Option<String>)> {
    artifact_details(packaging, None)
}

pub(crate) fn is_pom_packaging(packaging: &str) -> bool {
    packaging.trim().eq_ignore_ascii_case("pom")
}
