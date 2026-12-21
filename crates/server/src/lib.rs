//! The Elea server: the HTTP API under `/api`.

mod api;
mod store;

pub use api::{openapi, router};
pub use store::Store;

/// The product's display name, kept in one place so a rename touches one line.
pub const DISPLAY_NAME: &str = "Elea";
