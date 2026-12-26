/// Minimal linter configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinterConfig {
    pub unused_variables: bool,
    pub empty_block: bool,
    pub naming: bool,
    pub type_errors: bool,
}

impl Default for LinterConfig {
    fn default() -> Self {
        Self {
            unused_variables: true,
            empty_block: true,
            naming: true,
            type_errors: true,
        }
    }
}
