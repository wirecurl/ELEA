//! Types of the Elea HTTP API, shared by the server and its Rust clients.
//!
//! Bodies are JSON with camelCase fields. The server generates the OpenAPI document from these types;
//! a copy is checked in as `openapi.json` beside this crate's manifest.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The body of every error response. Clients map `error` to translated text; `message` is for logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    /// A stable `snake_case` code.
    pub error: String,
    /// An English description for logs, not shown to users.
    pub message: String,
}

/// The answer of the health check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: String,
    pub version: String,
}

/// What a client needs to know about the server before anyone signs in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub version: String,
    /// No account exists yet, so the first admin still has to be invited (`elea-server invite-admin`).
    pub needs_setup: bool,
}
