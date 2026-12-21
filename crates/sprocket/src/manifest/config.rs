use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct LibConfig {
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) path: Option<String>,
    #[serde(default, alias = "source-dirs", alias = "source_dirs")]
    pub(super) paths: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_or_vec")]
    pub(super) resources: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct BinConfig {
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(
        default,
        alias = "main-class",
        alias = "main_class",
        alias = "mainClass"
    )]
    pub(crate) main_class: Option<String>,
    #[serde(default)]
    pub(crate) path: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct BuildConfig {
    #[serde(default)]
    pub(super) release: Option<String>,
    #[serde(default, alias = "build-script", alias = "build_script")]
    pub(crate) script: Option<String>,
    #[serde(default, alias = "javac-args", alias = "javac_args", alias = "args")]
    pub(crate) javac_args: Vec<String>,
    #[serde(default)]
    pub(crate) encoding: Option<String>,
    #[serde(default)]
    pub(crate) parameters: Option<bool>,
    #[serde(
        default,
        alias = "main-class",
        alias = "main_class",
        alias = "mainClass"
    )]
    pub(crate) main_class: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct TestConfig {
    #[serde(default)]
    pub(super) path: Option<String>,
    #[serde(default, alias = "source-dirs", alias = "source_dirs")]
    pub(super) paths: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_or_vec")]
    pub(super) resources: Option<Vec<String>>,
}

fn deserialize_optional_string_or_vec<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrVec {
        One(String),
        Many(Vec<String>),
    }

    Option::<StringOrVec>::deserialize(deserializer).map(|value| match value {
        None => None,
        Some(StringOrVec::One(value)) => Some(vec![value]),
        Some(StringOrVec::Many(values)) => Some(values),
    })
}
