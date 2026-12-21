//! The state shared by every request handler.

use std::sync::Arc;

use crate::config::Config;
use crate::store::Store;

/// Everything a handler needs, cheap to clone.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    version: &'static str,
    config: Config,
    store: Store,
}

impl AppState {
    /// `version` is the server's version as reported to clients.
    #[must_use]
    pub fn new(version: &'static str, config: Config, store: Store) -> Self {
        Self { inner: Arc::new(Inner { version, config, store }) }
    }

    pub(crate) fn version(&self) -> &'static str {
        self.inner.version
    }

    pub(crate) fn config(&self) -> &Config {
        &self.inner.config
    }

    pub(crate) fn store(&self) -> &Store {
        &self.inner.store
    }
}
