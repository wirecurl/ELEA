use crate::AddressProblem;

/// Everything that can go wrong when talking to a server.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid server address: {0}")]
    InvalidAddress(#[from] AddressProblem),
    /// The request would change the server, but the account is read-only. Nothing was sent.
    #[error("the account is read-only")]
    ReadOnly,
    #[error("could not reach the server: {0}")]
    Network(#[source] reqwest::Error),
    #[error("the server rejected the API key")]
    Unauthorized,
    #[error("the API key lacks the permission for this action")]
    Forbidden,
    #[error("not found on the server")]
    NotFound,
    #[error("the server answered {status}: {message}")]
    Server { status: u16, message: String },
    #[error("unexpected response from the server: {0}")]
    Malformed(String),
    #[error("Immich {found} is not supported, it needs to be {required} or later")]
    UnsupportedVersion { found: String, required: String },
}

impl Error {
    /// Whether retrying the same request later can succeed.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Server { status, .. } => *status >= 500 || *status == 429,
            _ => false,
        }
    }
}
