use alloc::collections::BTreeMap;
use alloc::string::String;

use crate::config::LspConfig;

/// Minimal JSON-RPC/LSP server state.
#[derive(Debug, Default)]
pub struct Server {
    pub(super) documents: BTreeMap<String, String>,
    pub(super) config: LspConfig,
    pub(super) shutdown_requested: bool,
    pub(super) exit_requested: bool,
}

impl Server {
    #[must_use]
    pub fn new(config: LspConfig) -> Self {
        Self {
            documents: BTreeMap::new(),
            config,
            shutdown_requested: false,
            exit_requested: false,
        }
    }

    #[must_use]
    pub const fn is_shutdown_requested(&self) -> bool {
        self.shutdown_requested
    }

    #[must_use]
    pub const fn is_exit_requested(&self) -> bool {
        self.exit_requested
    }

    #[must_use]
    pub fn document(&self, uri: &str) -> Option<&str> {
        self.documents.get(uri).map(String::as_str)
    }
}
