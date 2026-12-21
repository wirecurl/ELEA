//! The Elea server: the HTTP API under `/api`.

mod api;
mod config;
mod db;
mod error;
mod state;
mod store;
#[cfg(test)]
mod testing;

pub use api::{openapi, router};
pub use config::Config;
pub use state::AppState;
pub use store::Store;

/// The product's display name, kept in one place so a rename touches one line.
pub const DISPLAY_NAME: &str = "Elea";
