use sprocket_formatter::FormatterConfig;
use sprocket_linter::LinterConfig;

/// Configuration for the language server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LspConfig {
    pub formatter: FormatterConfig,
    pub linter: LinterConfig,
}
