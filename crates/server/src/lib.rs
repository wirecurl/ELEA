//! The Elea server: the HTTP API under `/api`.

mod api;

pub use api::{openapi, router};

/// The product's display name, kept in one place so a rename touches one line.
pub const DISPLAY_NAME: &str = "Elea";
