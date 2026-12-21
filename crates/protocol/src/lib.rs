//! Types of the Elea HTTP API, shared by the server and its Rust clients.
//!
//! Bodies are JSON with camelCase fields. The server generates the OpenAPI document from these types;
//! a copy is checked in as `openapi.json` beside this crate's manifest.

use std::fmt;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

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

/// The signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: Uuid,
    pub username: String,
    pub name: String,
    pub is_admin: bool,
    pub personal_library_id: Uuid,
}

/// What an invitation link grants, shown before it is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InvitationInfo {
    /// The account will be an admin.
    pub admin: bool,
}

/// Accepting an invitation: the new account's sign-in and display name.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvitationAccept {
    /// 1 to 64 characters of `a-z`, `0-9`, `.`, `_` and `-`; upper case is lowered.
    pub username: String,
    /// 1 to 100 characters after trimming.
    pub name: String,
    /// 10 to 1024 bytes.
    pub password: String,
}

impl fmt::Debug for InvitationAccept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvitationAccept")
            .field("username", &self.username)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Signing in to the web app with a password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionCreate {
    pub username: String,
    pub password: String,
}

impl fmt::Debug for SessionCreate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionCreate").field("username", &self.username).finish_non_exhaustive()
    }
}
