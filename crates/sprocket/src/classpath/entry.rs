use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub(crate) struct ClasspathEntry {
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) classifier: Option<String>,
    pub(crate) kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) workspace_member: Option<String>,
}

impl ClasspathEntry {
    pub(crate) fn ga(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Classpaths {
    pub(crate) compile: Vec<ClasspathEntry>,
    pub(crate) runtime: Vec<ClasspathEntry>,
    pub(crate) test: Vec<ClasspathEntry>,
    pub(crate) processor: Vec<ClasspathEntry>,
}
