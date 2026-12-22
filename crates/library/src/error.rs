/// Everything that can go wrong in the library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Server(#[from] elea_immich::Error),
    #[error("the local store failed: {0}")]
    Store(#[from] rusqlite::Error),
    #[error("a file could not be read or written: {0}")]
    Io(#[from] std::io::Error),
    #[error("the image could not be decoded: {0}")]
    Decode(String),
    #[error("no account is signed in")]
    SignedOut,
    #[error("the system keyring failed: {0}")]
    Keyring(String),
    #[error("the asset is not in the library")]
    UnknownAsset,
    #[error("the user has no profile picture")]
    NoPicture,
}

/// What the user is told about an [`Error`]; the message adds the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The server could not be reached or is struggling; trying again later can help.
    Offline,
    InvalidAddress,
    /// The server rejected the key, or the key lacks a permission.
    Unauthorized,
    UnsupportedServer,
    /// The account is read-only and nothing was sent.
    ReadOnly,
    Keyring,
    Other,
}

impl Error {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Server(error) if error.is_transient() => ErrorKind::Offline,
            Self::Server(elea_immich::Error::InvalidAddress(_)) => ErrorKind::InvalidAddress,
            Self::Server(elea_immich::Error::Unauthorized | elea_immich::Error::Forbidden) => ErrorKind::Unauthorized,
            Self::Server(elea_immich::Error::UnsupportedVersion { .. }) => ErrorKind::UnsupportedServer,
            Self::Server(elea_immich::Error::ReadOnly) => ErrorKind::ReadOnly,
            Self::Keyring(_) => ErrorKind::Keyring,
            _ => ErrorKind::Other,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_server_error() {
        let server = |error| Error::Server(error).kind();
        assert_eq!(server(elea_immich::Error::Unauthorized), ErrorKind::Unauthorized);
        assert_eq!(server(elea_immich::Error::Forbidden), ErrorKind::Unauthorized);
        assert_eq!(server(elea_immich::Error::ReadOnly), ErrorKind::ReadOnly);
        assert_eq!(server(elea_immich::Error::InvalidAddress("x".into())), ErrorKind::InvalidAddress);
        assert_eq!(server(elea_immich::Error::Server { status: 503, message: String::new() }), ErrorKind::Offline);
        assert_eq!(server(elea_immich::Error::Server { status: 400, message: String::new() }), ErrorKind::Other);
        assert_eq!(
            server(elea_immich::Error::UnsupportedVersion { found: "2.0.0".into(), required: "3.0.0".into() }),
            ErrorKind::UnsupportedServer
        );
        assert_eq!(Error::Keyring("locked".into()).kind(), ErrorKind::Keyring);
        assert_eq!(Error::SignedOut.kind(), ErrorKind::Other);
    }
}
