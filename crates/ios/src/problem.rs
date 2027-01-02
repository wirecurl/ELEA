use elea_library::{AddressProblem, Error, ErrorKind};

/// What the app tells the user when something did not work.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum Problem {
    #[error("the address is empty")]
    AddressEmpty,
    #[error("the address is malformed")]
    AddressMalformed,
    #[error("the address has a scheme other than HTTP")]
    AddressScheme,
    #[error("plain HTTP outside the local network")]
    AddressPlainHttp,
    #[error("the address contains credentials")]
    AddressCredentials,
    #[error("the address contains a query or fragment")]
    AddressQuery,
    #[error("the server cannot be reached")]
    Unreachable,
    /// iOS may be what keeps the app from it, which looks the same from here.
    #[error("the server on the local network cannot be reached")]
    UnreachableNearby,
    #[error("no trusted TLS connection")]
    Tls,
    #[error("not an Elea server")]
    NotElea,
    #[error("nobody has an account on the server yet")]
    NeedsSetup,
    #[error("wrong username or password")]
    WrongCredentials,
    #[error("too many attempts to sign in")]
    TooManyAttempts,
    #[error("the sign-in was cancelled")]
    Cancelled,
    #[error("the browser did not answer in time")]
    TimedOut,
    /// The server signed this device out.
    #[error("signed out by the server")]
    Expired,
    #[error("the keychain failed")]
    NotStored,
    #[error("smart search is turned off")]
    SearchDisabled,
    #[error("smart search is being set up")]
    SearchNotReady,
    #[error("smart search cannot run")]
    SearchUnavailable,
    /// They were made one with somebody or have no faces left.
    #[error("the person is gone")]
    PersonGone,
    #[error("the faces are gone or show somebody else")]
    FacesGone,
    /// The photo was turned or cropped since the frame was put there.
    #[error("the photo shows another picture")]
    PictureChanged,
    #[error("there is a face already")]
    PlaceTaken,
    #[error("the photo takes no more frames")]
    TooManyFaces,
    /// Someone moved the photo there, which wins over edits.
    #[error("the photo is in the trash")]
    InTrash,
    /// A newer app edited the photo, and what it knows more would be lost.
    #[error("a later version edited the photo")]
    LaterEdit,
    #[error("there are as many presets as there may be")]
    TooManyPresets,
    #[error("{details}")]
    Failed { details: String },
}

impl Problem {
    /// What came of a request to `server`, the address as it was typed or stored.
    pub(crate) fn of(error: &Error, server: &str) -> Self {
        if let Error::Server(elea_immich::Error::InvalidAddress(problem)) = error {
            return match problem {
                AddressProblem::Empty => Self::AddressEmpty,
                AddressProblem::Malformed(_) => Self::AddressMalformed,
                AddressProblem::UnsupportedScheme(_) => Self::AddressScheme,
                AddressProblem::PlainHttp => Self::AddressPlainHttp,
                AddressProblem::Credentials => Self::AddressCredentials,
                AddressProblem::QueryOrFragment => Self::AddressQuery,
            };
        }
        Self::of_kind(error.kind(), error.to_string(), server)
    }

    pub(crate) fn of_kind(kind: ErrorKind, details: String, server: &str) -> Self {
        match kind {
            ErrorKind::Offline => {
                if elea_immich::parse_server_address(server).is_ok_and(|url| elea_immich::is_local(&url)) {
                    Self::UnreachableNearby
                } else {
                    Self::Unreachable
                }
            }
            ErrorKind::Tls => Self::Tls,
            ErrorKind::AnotherServer => Self::NotElea,
            ErrorKind::InvalidCredentials => Self::WrongCredentials,
            ErrorKind::TooManyAttempts => Self::TooManyAttempts,
            ErrorKind::Cancelled => Self::Cancelled,
            ErrorKind::TimedOut => Self::TimedOut,
            ErrorKind::SignedOut => Self::Expired,
            ErrorKind::Keyring => Self::NotStored,
            ErrorKind::SearchDisabled => Self::SearchDisabled,
            ErrorKind::SearchNotReady => Self::SearchNotReady,
            ErrorKind::SearchUnavailable => Self::SearchUnavailable,
            ErrorKind::PersonGone => Self::PersonGone,
            ErrorKind::FacesGone => Self::FacesGone,
            ErrorKind::PictureChanged => Self::PictureChanged,
            ErrorKind::PlaceTaken => Self::PlaceTaken,
            ErrorKind::TooManyFaces => Self::TooManyFaces,
            ErrorKind::AssetTrashed => Self::InTrash,
            ErrorKind::LaterEdit => Self::LaterEdit,
            ErrorKind::TooManyPresets => Self::TooManyPresets,
            _ => Self::Failed { details },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_nearby_that_does_not_answer_is_told_apart() {
        let offline = |server: &str| Problem::of_kind(ErrorKind::Offline, String::new(), server);
        assert_eq!(offline("http://192.168.1.5:8470"), Problem::UnreachableNearby);
        assert_eq!(offline("https://nas.local/"), Problem::UnreachableNearby);
        assert_eq!(offline("photos.example.com"), Problem::Unreachable);
    }

    #[test]
    fn what_has_no_words_of_its_own_keeps_its_details() {
        let problem = Problem::of(&Error::UnknownAsset, "https://photos.example.com/");
        assert_eq!(problem, Problem::Failed { details: Error::UnknownAsset.to_string() });
    }
}
