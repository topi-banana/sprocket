/// Minimal formatting configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatterConfig {
    /// Number of spaces per indentation level.
    pub indent_width: usize,
    /// Use tab characters for indentation instead of spaces.
    pub use_tabs: bool,
}

impl Default for FormatterConfig {
    fn default() -> Self {
        Self {
            indent_width: 4,
            use_tabs: false,
        }
    }
}

impl FormatterConfig {
    #[must_use]
    pub const fn new(indent_width: usize, use_tabs: bool) -> Self {
        Self {
            indent_width,
            use_tabs,
        }
    }
}
