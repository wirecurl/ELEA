/// Everything that can go wrong in the library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Server(#[from] elea_immich::Error),
    #[error(transparent)]
    Elea(#[from] crate::elea::Error),
    #[error("the local store failed: {0}")]
    Store(#[from] rusqlite::Error),
    #[error("a file could not be read or written: {0}")]
    Io(#[from] std::io::Error),
    /// In the folder the user chose for it.
    #[error("the file could not be saved: {0}")]
    Unsaved(#[source] std::io::Error),
    #[error("the image could not be decoded: {0}")]
    Decode(String),
    #[error("no account is signed in")]
    SignedOut,
    #[error("the system keyring failed: {0}")]
    Keyring(String),
    #[error("the asset is not in the library")]
    UnknownAsset,
    #[error("the asset is not in the album")]
    NotInAlbum,
    #[error("some of the assets cannot be moved there")]
    Unmovable,
    #[error("the asset is in the trash")]
    Trashed,
    #[error("only photos can be edited")]
    NotAPhoto,
    #[error("a later version edited the photo")]
    LaterEdit,
    #[error("the map of the subject of the photo is not kept on this computer")]
    SubjectNotKept,
    #[error("the server took too long to look for the subject of the photo")]
    SubjectTookTooLong,
    #[error("the photo has no such version")]
    UnknownVersion,
    #[error("another version has this name")]
    VersionExists,
    #[error("the photo has as many versions as there may be")]
    TooManyVersions,
    #[error("a version cannot have this name")]
    InvalidVersionName,
    #[error("only videos can be trimmed")]
    NotAVideo,
    #[error("the video has no such part")]
    InvalidTrim,
    #[error("the server has yet to hear what is to be exported")]
    HeldUp(ErrorKind),
    #[error("the export was cancelled")]
    ExportCancelled,
    #[error("the user is not in a shared library")]
    NotMember,
    #[error("the user is not on the server any more")]
    UnknownUser,
    #[error("the link is not there any more")]
    UnknownLink,
    #[error("the file of a guest is not there any more")]
    UnknownGuestFile,
    #[error("the invitation is not open any more")]
    UnknownInvitation,
    #[error("the day is out of range")]
    InvalidDay,
    #[error("the time is out of range")]
    InvalidMoment,
    #[error("the correction cannot be undone any more")]
    UnknownCorrection,
    #[error("the notice is not there any more")]
    UnknownNotice,
    #[error("the picture is not kept on this computer")]
    NotKept,
    #[error("the server has yet to say which place this is")]
    UnknownPlace,
    #[error("the user has no profile picture")]
    NoPicture,
    #[error("the face is not there any more")]
    UnknownFace,
    #[error("the photo shows another picture than the place of the face is in")]
    PictureChanged,
    #[error("the photo has a face at this place")]
    PlaceTaken,
    #[error("the server does not offer this")]
    Unsupported,
    #[error("the sign-in was cancelled")]
    SignInCancelled,
    #[error("the browser did not bring the sign-in back in time")]
    SignInTimedOut,
}

impl From<elea_editing::SizeMismatch> for Error {
    fn from(error: elea_editing::SizeMismatch) -> Self {
        Self::Decode(error.to_string())
    }
}

/// What the user is told about an [`Error`]; the message adds the details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The server could not be reached or is struggling; trying again later can help.
    Offline,
    InvalidAddress,
    /// The server rejected the key, or the key lacks a permission.
    Unauthorized,
    /// The server signed this install out; signing in again continues with the local copy.
    SignedOut,
    UnsupportedServer,
    /// The account is read-only and nothing was sent.
    ReadOnly,
    Keyring,
    /// The username or the password is wrong.
    InvalidCredentials,
    /// The password that was to confirm who the user is does not fit.
    WrongPassword,
    /// The area of what the user hides is closed.
    HiddenClosed,
    /// Too many failed sign-ins; the server waits before it takes another.
    TooManyAttempts,
    /// The server's certificate is not trusted, or the connection is no TLS.
    Tls,
    /// What answers at the address is not an Elea server.
    AnotherServer,
    /// The assets no longer exist, or the user no longer sees them.
    AssetsGone,
    /// Someone moved the asset to the trash, which wins over edits.
    AssetTrashed,
    /// The asset is in no stack any more, so none can show as it.
    NotStacked,
    /// Only who added an asset to the shared library may delete it for good.
    NotContributor,
    /// Some assets cannot move to the other library: they are in the trash, gone, or someone else added them.
    Unmovable,
    /// Only photos can be turned and cropped, no videos.
    NotAPhoto,
    /// The photo was edited with settings only a later version knows.
    LaterEdit,
    /// The settings of an edit do not fit the photo.
    InvalidEdit,
    /// The photo has a mask of its subject, and the server, which has the map of it, cannot be reached.
    SubjectNotKept,
    /// The server does not have the map of a subject any more.
    SubjectGone,
    /// Admins turned off that the server looks for subjects.
    SubjectsDisabled,
    /// The server has yet to get the model that finds subjects.
    SubjectsNotReady,
    /// Too many photos wait for the server to find their subject.
    TooManySubjects,
    /// The server has too little memory left now to look for a subject.
    ServerMemoryLow,
    /// The server could not look for the subject.
    SubjectFailed,
    /// The photo is not kept under this name any more, or was never in the state that was to be kept.
    VersionGone,
    /// Another version of the photo has the name.
    VersionExists,
    /// The photo has as many versions as there may be.
    TooManyVersions,
    /// The name of a version has 1 to 80 characters without control characters.
    InvalidVersionName,
    /// What was to be kept is the original, which is always there.
    OriginalKept,
    /// The server is too old to keep versions.
    VersionsUnsupported,
    /// Only videos can be trimmed.
    NotAVideo,
    /// The video is not as long as the part that was to be left of it, or less than a second would be left.
    InvalidTrim,
    /// The server cannot make the file of what an asset shows, such as the part of a trimmed video.
    RenditionUnavailable,
    /// The server is there, but not the disk or network storage that it keeps the originals on; trying again later can
    /// help.
    OriginalsAway,
    /// The user has as many presets as there may be.
    TooManyPresets,
    /// The user has as many pins as there may be.
    TooManyPins,
    /// The user is not in a shared library, or not any more.
    NotMember,
    /// The server has a shared library, which the user is not in; there is at most one.
    SharedLibraryExists,
    AlreadyMember,
    AlreadyInvited,
    /// The user to invite has no account on the server any more.
    UnknownUser,
    /// The invitation was answered or its library is gone.
    InvitationGone,
    /// The person was merged with someone or has no faces left.
    PersonGone,
    /// The faces are gone or show someone else.
    FacesGone,
    /// The photo was turned or cropped since the frame of a face was put on it.
    PictureChanged,
    /// The photo was edited elsewhere meanwhile, so the edit made here was not taken.
    EditOutdated,
    /// The photo has a face where another was put, as when two members mark the same one.
    PlaceTaken,
    /// Users drew as many frames in the photo as it takes.
    TooManyFaces,
    /// Only frames users drew can be moved, and this one is the server's.
    FaceNotDrawn,
    /// People and faces of two libraries do not mix.
    AnotherLibrary,
    /// What was to be undone is too old or gone.
    UndoGone,
    /// The album was deleted, or is no longer shared with the user.
    AlbumGone,
    TripGone,
    /// Only the owner of an album may do this, or somebody who may add to it.
    AlbumForbidden,
    /// Only who added something to an album or whose album it is takes it out.
    AlbumEntryForbidden,
    /// The album fills itself.
    SmartAlbum,
    /// The album is not shared with this person any more.
    NotAlbumMember,
    /// The criteria of the album leave something out, which others could tell from what it shows.
    AlbumNotShareable,
    /// The link to an album was revoked.
    LinkGone,
    /// Some of what guests sent was decided about already.
    GuestFilesGone,
    /// The server has yet to look into some of what guests sent.
    GuestFilesNotReady,
    /// The last day of a link is over.
    LinkExpiryPast,
    /// Others see the album and would see whatever its new criteria match, which the user has to accept.
    FuturePhotosNotAccepted,
    /// A person, place or album among the criteria is gone, or out of the user's sight.
    CriteriaGone,
    /// What was to be the cover of an album is not in it any more.
    NotInAlbum,
    /// The album does not allow downloads of what others added.
    DownloadsForbidden,
    /// A capture time is from 1800 to tomorrow.
    ImplausibleTime,
    /// Some of the assets have no capture time to change.
    NoCaptureTime,
    /// The server does not offer this.
    Unsupported,
    /// The sign-in through the browser was cancelled there or in the app, or an export in the app.
    Cancelled,
    /// The browser did not bring the sign-in back in time.
    TimedOut,
    /// The server's smart search is turned off.
    SearchDisabled,
    /// It is still getting its model ready.
    SearchNotReady,
    /// It cannot run its model.
    SearchUnavailable,
    /// Too little space is left on the server.
    ServerFull,
    /// The copies of the user would hold more than the server keeps.
    CopiesTooLarge,
    /// The user ordered as many copies as they may at a time.
    TooManyCopies,
    /// The server gave the copies up.
    CopiesGone,
    /// The text for copies has characters the server cannot draw.
    TextNotDrawable,
    /// No space is left where a file was to be saved.
    DiskFull,
    /// The user may not save files in the folder they chose.
    FolderForbidden,
    /// The folder a file was to be saved in is not there, or not any more.
    FolderGone,
    Other,
}

impl Error {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        use crate::elea::Error as Elea;
        match self {
            Self::Server(elea_immich::Error::Network(error)) | Self::Elea(Elea::Network(error)) if is_tls(error) => {
                ErrorKind::Tls
            }
            Self::Server(error) if error.is_transient() => ErrorKind::Offline,
            Self::Server(elea_immich::Error::InvalidAddress(_)) => ErrorKind::InvalidAddress,
            Self::Server(elea_immich::Error::Unauthorized | elea_immich::Error::Forbidden) => ErrorKind::Unauthorized,
            Self::Elea(Elea::SignedOut) => ErrorKind::SignedOut,
            Self::Elea(Elea::AnotherServer(_)) => ErrorKind::AnotherServer,
            Self::Server(elea_immich::Error::UnsupportedVersion { .. }) => ErrorKind::UnsupportedServer,
            Self::Server(elea_immich::Error::ReadOnly) => ErrorKind::ReadOnly,
            Self::Elea(error) => refused(error),
            Self::Unsaved(error) => unsaved(error.kind()),
            Self::Keyring(_) => ErrorKind::Keyring,
            Self::NotInAlbum => ErrorKind::NotInAlbum,
            Self::Unmovable => ErrorKind::Unmovable,
            Self::Trashed => ErrorKind::AssetTrashed,
            Self::NotAPhoto => ErrorKind::NotAPhoto,
            Self::LaterEdit => ErrorKind::LaterEdit,
            Self::SubjectNotKept => ErrorKind::SubjectNotKept,
            Self::SubjectTookTooLong => ErrorKind::SubjectFailed,
            Self::UnknownVersion => ErrorKind::VersionGone,
            Self::VersionExists => ErrorKind::VersionExists,
            Self::TooManyVersions => ErrorKind::TooManyVersions,
            Self::InvalidVersionName => ErrorKind::InvalidVersionName,
            Self::NotAVideo => ErrorKind::NotAVideo,
            Self::InvalidTrim => ErrorKind::InvalidTrim,
            Self::HeldUp(reason) => *reason,
            Self::NotMember => ErrorKind::NotMember,
            Self::UnknownUser => ErrorKind::UnknownUser,
            Self::UnknownLink => ErrorKind::LinkGone,
            Self::UnknownGuestFile => ErrorKind::GuestFilesGone,
            Self::UnknownInvitation => ErrorKind::InvitationGone,
            Self::InvalidMoment => ErrorKind::ImplausibleTime,
            Self::UnknownCorrection => ErrorKind::UndoGone,
            Self::UnknownFace => ErrorKind::FacesGone,
            Self::PictureChanged => ErrorKind::PictureChanged,
            Self::PlaceTaken => ErrorKind::PlaceTaken,
            Self::Unsupported => ErrorKind::Unsupported,
            Self::SignInCancelled | Self::ExportCancelled => ErrorKind::Cancelled,
            Self::SignInTimedOut => ErrorKind::TimedOut,
            _ => ErrorKind::Other,
        }
    }
}

/// What an Elea server refused, by the code of its answer.
fn refused(error: &crate::elea::Error) -> ErrorKind {
    use crate::elea::code;

    match error.code() {
        Some(code::INVALID_CREDENTIALS) => ErrorKind::InvalidCredentials,
        Some(code::WRONG_PASSWORD) => ErrorKind::WrongPassword,
        Some(code::CONFIRMATION_REQUIRED) => ErrorKind::HiddenClosed,
        Some(code::TOO_MANY_ATTEMPTS) => ErrorKind::TooManyAttempts,
        Some(code::ASSET_NOT_FOUND | code::ASSETS_NOT_FOUND | code::PLACE_NOT_FOUND) => ErrorKind::AssetsGone,
        Some(code::ASSET_TRASHED) => ErrorKind::AssetTrashed,
        Some(code::ASSET_NOT_STACKED) => ErrorKind::NotStacked,
        Some(code::DELETE_FORBIDDEN) => ErrorKind::NotContributor,
        Some(code::MOVE_FORBIDDEN) => ErrorKind::Unmovable,
        Some(code::NOT_A_PHOTO) => ErrorKind::NotAPhoto,
        Some(code::INVALID_EDIT) => ErrorKind::InvalidEdit,
        Some(code::MAP_NOT_FOUND) => ErrorKind::SubjectGone,
        Some(code::SUBJECTS_DISABLED) => ErrorKind::SubjectsDisabled,
        Some(code::MODEL_NOT_READY) => ErrorKind::SubjectsNotReady,
        Some(code::TOO_MANY_SUBJECTS) => ErrorKind::TooManySubjects,
        Some(code::NOT_ENOUGH_MEMORY) => ErrorKind::ServerMemoryLow,
        Some(code::SUBJECT_FAILED) => ErrorKind::SubjectFailed,
        Some(code::VERSION_NOT_FOUND) => ErrorKind::VersionGone,
        Some(code::VERSION_EXISTS) => ErrorKind::VersionExists,
        Some(code::TOO_MANY_VERSIONS) => ErrorKind::TooManyVersions,
        Some(code::INVALID_VERSION_NAME) => ErrorKind::InvalidVersionName,
        Some(code::NOT_A_VIDEO) => ErrorKind::NotAVideo,
        Some(code::INVALID_TRIM) => ErrorKind::InvalidTrim,
        Some(code::RENDITION_UNAVAILABLE) => ErrorKind::RenditionUnavailable,
        Some(code::ORIGINALS_UNAVAILABLE) => ErrorKind::OriginalsAway,
        Some(code::TOO_MANY_PRESETS) => ErrorKind::TooManyPresets,
        Some(code::TOO_MANY_PINS) => ErrorKind::TooManyPins,
        Some(code::NOT_A_MEMBER | code::SHARED_LIBRARY_NOT_FOUND) => ErrorKind::NotMember,
        Some(code::SHARED_LIBRARY_EXISTS) => ErrorKind::SharedLibraryExists,
        Some(code::ALREADY_MEMBER) => ErrorKind::AlreadyMember,
        Some(code::ALREADY_INVITED) => ErrorKind::AlreadyInvited,
        Some(code::USER_NOT_FOUND) => ErrorKind::UnknownUser,
        Some(code::LIBRARY_INVITATION_NOT_FOUND) => ErrorKind::InvitationGone,
        Some(code::PERSON_NOT_FOUND) => ErrorKind::PersonGone,
        Some(code::FACES_NOT_FOUND | code::FACE_NOT_FOUND) => ErrorKind::FacesGone,
        Some(code::PICTURE_CHANGED) => ErrorKind::PictureChanged,
        Some(code::PLACE_TAKEN) => ErrorKind::PlaceTaken,
        Some(code::TOO_MANY_FACES) => ErrorKind::TooManyFaces,
        Some(code::FACE_NOT_DRAWN) => ErrorKind::FaceNotDrawn,
        Some(code::ANOTHER_LIBRARY) => ErrorKind::AnotherLibrary,
        Some(
            code::EDIT_NOT_FOUND
            | code::CORRECTION_NOT_FOUND
            | code::PHOTO_EDIT_NOT_FOUND
            | code::VIDEO_TRIM_NOT_FOUND
            | code::ALBUM_CHANGE_NOT_FOUND
            | code::HIDING_NOT_FOUND,
        ) => ErrorKind::UndoGone,
        Some(code::ALBUM_NOT_FOUND) => ErrorKind::AlbumGone,
        Some(code::TRIP_NOT_FOUND) => ErrorKind::TripGone,
        Some(code::ALBUM_FORBIDDEN) => ErrorKind::AlbumForbidden,
        Some(code::ALBUM_ENTRY_FORBIDDEN) => ErrorKind::AlbumEntryForbidden,
        Some(code::SMART_ALBUM) => ErrorKind::SmartAlbum,
        Some(code::ALBUM_MEMBER_NOT_FOUND) => ErrorKind::NotAlbumMember,
        Some(code::ALBUM_NOT_SHAREABLE) => ErrorKind::AlbumNotShareable,
        Some(code::LINK_NOT_FOUND) => ErrorKind::LinkGone,
        Some(code::GUEST_FILE_NOT_FOUND) => ErrorKind::GuestFilesGone,
        Some(code::GUEST_FILES_NOT_READY) => ErrorKind::GuestFilesNotReady,
        Some(code::INVALID_LINK_EXPIRY) => ErrorKind::LinkExpiryPast,
        Some(code::FUTURE_PHOTOS_NOT_ACCEPTED) => ErrorKind::FuturePhotosNotAccepted,
        Some(code::CRITERIA_GONE) => ErrorKind::CriteriaGone,
        Some(code::ASSET_NOT_IN_ALBUM) => ErrorKind::NotInAlbum,
        Some(code::DOWNLOADS_NOT_ALLOWED) => ErrorKind::DownloadsForbidden,
        Some(code::INVALID_CAPTURE_TIME) => ErrorKind::ImplausibleTime,
        Some(code::NO_CAPTURE_TIME) => ErrorKind::NoCaptureTime,
        Some(code::SEARCH_DISABLED) => ErrorKind::SearchDisabled,
        Some(code::SEARCH_NOT_READY) => ErrorKind::SearchNotReady,
        Some(code::SEARCH_UNAVAILABLE) => ErrorKind::SearchUnavailable,
        Some(code::INSUFFICIENT_STORAGE) => ErrorKind::ServerFull,
        Some(code::COPY_TOO_LARGE) => ErrorKind::CopiesTooLarge,
        Some(code::TOO_MANY_COPIES) => ErrorKind::TooManyCopies,
        Some(code::COPY_NOT_FOUND) => ErrorKind::CopiesGone,
        Some(code::TEXT_NOT_DRAWABLE) => ErrorKind::TextNotDrawable,
        _ if error.is_transient() => ErrorKind::Offline,
        _ => ErrorKind::Other,
    }
}

/// Why a file could not be saved where the user wants it.
fn unsaved(reason: std::io::ErrorKind) -> ErrorKind {
    use std::io::ErrorKind as Io;

    match reason {
        Io::StorageFull | Io::QuotaExceeded => ErrorKind::DiskFull,
        Io::PermissionDenied | Io::ReadOnlyFilesystem => ErrorKind::FolderForbidden,
        Io::NotFound | Io::NotADirectory => ErrorKind::FolderGone,
        _ => ErrorKind::Other,
    }
}

/// Whether the connection failed in TLS: an untrusted certificate, or a server that speaks no TLS.
fn is_tls(error: &reqwest::Error) -> bool {
    let mut next: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = next {
        if error.is::<rustls::Error>() {
            return true;
        }
        // The TLS layer reports through I/O errors, nested ones too, whose source() skips the error they wrap.
        next = match error.downcast_ref::<std::io::Error>().and_then(std::io::Error::get_ref) {
            Some(wrapped) => Some(wrapped),
            None => error.source(),
        };
    }
    false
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
        assert_eq!(server(elea_immich::AddressProblem::Empty.into()), ErrorKind::InvalidAddress);
        assert_eq!(server(elea_immich::Error::Server { status: 503, message: String::new() }), ErrorKind::Offline);
        assert_eq!(server(elea_immich::Error::Server { status: 400, message: String::new() }), ErrorKind::Other);
        assert_eq!(
            server(elea_immich::Error::UnsupportedVersion { found: "2.0.0".into(), required: "3.0.0".into() }),
            ErrorKind::UnsupportedServer
        );
        assert_eq!(Error::Keyring("locked".into()).kind(), ErrorKind::Keyring);
        assert_eq!(Error::SignedOut.kind(), ErrorKind::Other);
        assert_eq!(Error::NotInAlbum.kind(), ErrorKind::NotInAlbum);
        assert_eq!(Error::Unmovable.kind(), ErrorKind::Unmovable);
        assert_eq!(Error::Trashed.kind(), ErrorKind::AssetTrashed);
        assert_eq!(Error::NotAPhoto.kind(), ErrorKind::NotAPhoto);
        assert_eq!(Error::LaterEdit.kind(), ErrorKind::LaterEdit);
        assert_eq!(Error::NotMember.kind(), ErrorKind::NotMember);
        assert_eq!(Error::UnknownUser.kind(), ErrorKind::UnknownUser);
        assert_eq!(Error::UnknownLink.kind(), ErrorKind::LinkGone);
        assert_eq!(Error::UnknownGuestFile.kind(), ErrorKind::GuestFilesGone);
        assert_eq!(Error::UnknownInvitation.kind(), ErrorKind::InvitationGone);
        assert_eq!(Error::UnknownFace.kind(), ErrorKind::FacesGone);
        assert_eq!(Error::PictureChanged.kind(), ErrorKind::PictureChanged);
        assert_eq!(Error::PlaceTaken.kind(), ErrorKind::PlaceTaken);
        assert_eq!(Error::UnknownVersion.kind(), ErrorKind::VersionGone);
        assert_eq!(Error::VersionExists.kind(), ErrorKind::VersionExists);
        assert_eq!(Error::TooManyVersions.kind(), ErrorKind::TooManyVersions);
        assert_eq!(Error::InvalidVersionName.kind(), ErrorKind::InvalidVersionName);
        assert_eq!(Error::NotAVideo.kind(), ErrorKind::NotAVideo);
        assert_eq!(Error::InvalidTrim.kind(), ErrorKind::InvalidTrim);
        assert_eq!(Error::HeldUp(ErrorKind::Offline).kind(), ErrorKind::Offline);
        assert_eq!(Error::SignInCancelled.kind(), ErrorKind::Cancelled);
        assert_eq!(Error::ExportCancelled.kind(), ErrorKind::Cancelled);
        assert_eq!(Error::SignInTimedOut.kind(), ErrorKind::TimedOut);
    }

    #[test]
    fn kinds_follow_the_elea_error() {
        use crate::elea::{Error as Elea, code};
        let api = |status, code: &str| {
            let (code, message) = (code.to_owned(), String::new());
            Error::Elea(Elea::Api { status, code, message, asset_ids: Vec::new() })
        };
        assert_eq!(Error::Elea(Elea::SignedOut).kind(), ErrorKind::SignedOut);
        assert_eq!(api(401, code::INVALID_CREDENTIALS).kind(), ErrorKind::InvalidCredentials);
        assert_eq!(api(429, code::TOO_MANY_ATTEMPTS).kind(), ErrorKind::TooManyAttempts);
        assert_eq!(api(404, code::ASSETS_NOT_FOUND).kind(), ErrorKind::AssetsGone);
        assert_eq!(api(409, code::ASSET_TRASHED).kind(), ErrorKind::AssetTrashed);
        assert_eq!(api(409, code::ASSET_NOT_STACKED).kind(), ErrorKind::NotStacked);
        assert_eq!(api(403, code::DELETE_FORBIDDEN).kind(), ErrorKind::NotContributor);
        assert_eq!(api(403, code::MOVE_FORBIDDEN).kind(), ErrorKind::Unmovable);
        assert_eq!(api(403, code::NOT_A_MEMBER).kind(), ErrorKind::NotMember);
        assert_eq!(api(404, code::SHARED_LIBRARY_NOT_FOUND).kind(), ErrorKind::NotMember);
        assert_eq!(api(409, code::SHARED_LIBRARY_EXISTS).kind(), ErrorKind::SharedLibraryExists);
        assert_eq!(api(409, code::ALREADY_MEMBER).kind(), ErrorKind::AlreadyMember);
        assert_eq!(api(409, code::ALREADY_INVITED).kind(), ErrorKind::AlreadyInvited);
        assert_eq!(api(404, code::USER_NOT_FOUND).kind(), ErrorKind::UnknownUser);
        assert_eq!(api(404, code::LIBRARY_INVITATION_NOT_FOUND).kind(), ErrorKind::InvitationGone);
        assert_eq!(api(404, code::PERSON_NOT_FOUND).kind(), ErrorKind::PersonGone);
        assert_eq!(api(404, code::FACES_NOT_FOUND).kind(), ErrorKind::FacesGone);
        assert_eq!(api(404, code::FACE_NOT_FOUND).kind(), ErrorKind::FacesGone);
        assert_eq!(api(409, code::PICTURE_CHANGED).kind(), ErrorKind::PictureChanged);
        assert_eq!(api(409, code::PLACE_TAKEN).kind(), ErrorKind::PlaceTaken);
        assert_eq!(api(409, code::TOO_MANY_FACES).kind(), ErrorKind::TooManyFaces);
        assert_eq!(api(409, code::FACE_NOT_DRAWN).kind(), ErrorKind::FaceNotDrawn);
        assert_eq!(api(409, code::ANOTHER_LIBRARY).kind(), ErrorKind::AnotherLibrary);
        assert_eq!(api(409, code::NOT_A_PHOTO).kind(), ErrorKind::NotAPhoto);
        assert_eq!(api(400, code::INVALID_EDIT).kind(), ErrorKind::InvalidEdit);
        assert_eq!(api(409, code::TOO_MANY_PRESETS).kind(), ErrorKind::TooManyPresets);
        assert_eq!(api(409, code::TOO_MANY_PINS).kind(), ErrorKind::TooManyPins);
        assert_eq!(api(404, code::PLACE_NOT_FOUND).kind(), ErrorKind::AssetsGone);
        assert_eq!(api(404, code::EDIT_NOT_FOUND).kind(), ErrorKind::UndoGone);
        assert_eq!(api(404, code::PHOTO_EDIT_NOT_FOUND).kind(), ErrorKind::UndoGone);
        assert_eq!(api(404, code::VIDEO_TRIM_NOT_FOUND).kind(), ErrorKind::UndoGone);
        assert_eq!(api(404, code::VERSION_NOT_FOUND).kind(), ErrorKind::VersionGone);
        assert_eq!(api(409, code::VERSION_EXISTS).kind(), ErrorKind::VersionExists);
        assert_eq!(api(409, code::TOO_MANY_VERSIONS).kind(), ErrorKind::TooManyVersions);
        assert_eq!(api(400, code::INVALID_VERSION_NAME).kind(), ErrorKind::InvalidVersionName);
        assert_eq!(api(409, code::NOT_A_VIDEO).kind(), ErrorKind::NotAVideo);
        assert_eq!(api(400, code::INVALID_TRIM).kind(), ErrorKind::InvalidTrim);
        assert_eq!(api(404, code::RENDITION_UNAVAILABLE).kind(), ErrorKind::RenditionUnavailable);
        assert_eq!(api(404, code::ALBUM_CHANGE_NOT_FOUND).kind(), ErrorKind::UndoGone);
        assert_eq!(api(403, code::WRONG_PASSWORD).kind(), ErrorKind::WrongPassword);
        assert_eq!(api(403, code::CONFIRMATION_REQUIRED).kind(), ErrorKind::HiddenClosed);
        assert_eq!(api(404, code::HIDING_NOT_FOUND).kind(), ErrorKind::UndoGone);
        assert_eq!(api(404, code::ALBUM_NOT_FOUND).kind(), ErrorKind::AlbumGone);
        assert_eq!(api(404, code::TRIP_NOT_FOUND).kind(), ErrorKind::TripGone);
        assert_eq!(api(403, code::ALBUM_FORBIDDEN).kind(), ErrorKind::AlbumForbidden);
        assert_eq!(api(403, code::ALBUM_ENTRY_FORBIDDEN).kind(), ErrorKind::AlbumEntryForbidden);
        assert_eq!(api(409, code::SMART_ALBUM).kind(), ErrorKind::SmartAlbum);
        assert_eq!(api(404, code::ALBUM_MEMBER_NOT_FOUND).kind(), ErrorKind::NotAlbumMember);
        assert_eq!(api(409, code::ALBUM_NOT_SHAREABLE).kind(), ErrorKind::AlbumNotShareable);
        assert_eq!(api(404, code::LINK_NOT_FOUND).kind(), ErrorKind::LinkGone);
        assert_eq!(api(404, code::GUEST_FILE_NOT_FOUND).kind(), ErrorKind::GuestFilesGone);
        assert_eq!(api(409, code::GUEST_FILES_NOT_READY).kind(), ErrorKind::GuestFilesNotReady);
        assert_eq!(api(400, code::INVALID_LINK_EXPIRY).kind(), ErrorKind::LinkExpiryPast);
        assert_eq!(api(409, code::FUTURE_PHOTOS_NOT_ACCEPTED).kind(), ErrorKind::FuturePhotosNotAccepted);
        assert_eq!(api(409, code::CRITERIA_GONE).kind(), ErrorKind::CriteriaGone);
        assert_eq!(api(404, code::ASSET_NOT_IN_ALBUM).kind(), ErrorKind::NotInAlbum);
        assert_eq!(api(403, code::DOWNLOADS_NOT_ALLOWED).kind(), ErrorKind::DownloadsForbidden);
        assert_eq!(api(409, code::SEARCH_DISABLED).kind(), ErrorKind::SearchDisabled);
        assert_eq!(api(409, code::SEARCH_NOT_READY).kind(), ErrorKind::SearchNotReady);
        // Not offline: the server is there, its model is not.
        assert_eq!(api(503, code::SEARCH_UNAVAILABLE).kind(), ErrorKind::SearchUnavailable);
        assert_eq!(api(507, code::ORIGINALS_UNAVAILABLE).kind(), ErrorKind::OriginalsAway);
        assert_eq!(api(503, "unavailable").kind(), ErrorKind::Offline);
        assert_eq!(api(409, "command_conflict").kind(), ErrorKind::Other);
        assert_eq!(Error::Elea(Elea::Malformed("x".into())).kind(), ErrorKind::Other);
    }

    /// A plain HTTP server, reached with `https`, fails in TLS; a closed port is offline.
    #[test]
    fn tells_tls_failures_from_unreachable_servers() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let _ = std::io::Write::write_all(&mut stream.expect("stream"), b"HTTP/1.1 200 OK\r\n\r\n");
            }
        });
        // Bound but not listening: a port let go of may be taken by another test at once.
        let closed = tokio::net::TcpSocket::new_v4().expect("socket");
        closed.bind("127.0.0.1:0".parse().expect("address")).expect("port");
        let closed_port = closed.local_addr().expect("address").port();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let fail = |url: String| {
            let error = runtime.block_on(reqwest::get(url)).expect_err("a failure");
            Error::Elea(crate::elea::Error::Network(error)).kind()
        };
        assert_eq!(fail(format!("https://127.0.0.1:{port}/")), ErrorKind::Tls);
        assert_eq!(fail(format!("https://127.0.0.1:{closed_port}/")), ErrorKind::Offline);
    }
}
