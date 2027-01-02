//! The local library as the iOS app sees it. Every function that talks to the server or the store blocks: the app
//! calls them off its main thread.

use std::sync::Arc;

use elea_library::{BrowserPages, Event as LibraryEvent, Library, Paths, Secrets};

pub use albums::{Album, AlbumChange, AlbumOrder, AlbumRole};
pub use backup::{
    Answer, BackupSettings, BackupStatus, FailedFile, FileRole, PhoneAsset, PhoneBackup, PhoneFile, ReadFile, Upload,
    Verdict, WaitingAsset, Wish,
};
pub use edits::{
    Amount, BrightnessLeft, Cells, Channel, CloseUpGround, ColourPart, ColourRange, Corners, Cover, CropBox, CropGrip,
    CropState, Curve, CurvePoint, Detail, Development, Drawing, EditLock, EditMoment, EditSection, EditState,
    EditStatus, Edited, Finding, FitProblem, Fitted, FittedLook, Found, Framing, GrainShape, Improvable, ImprovedStage,
    ImprovementLack, ImprovementStart, Improving, LaidImprovement, LaidLook, Layer, Levelling, Light, LightSearch,
    LookKind, LookOffer, LookOffers, MaskArea, MaskBrush, MaskCircle, MaskGrip, MaskHandle, MaskJoining, MaskKind,
    MaskLimit, MaskList, MaskOutline, MaskPlace, MaskPoint, MaskRange, MaskState, MaskTint, Negative, NewMask, Offer,
    Opening, Painting, PersonSide, PersonState, PhotoEditor, Picking, PixelArea, Ratio, ReadPixels, Refinement,
    Retouch, Scale, SearchProblem, ShapeState, SomebodyState, Sought, SubjectSearch, Suit, Table, Texels, TintsLeft,
    Tone, Unedited, Widening, close_up_ground, improvements_of, mask_amounts, needed_to_refine, scale_of,
    usual_tolerance,
};
pub use people::{
    AlikePeople, Face, Faces, Frame, Guess, PeopleQuestions, PeopleStatus, Person, PhotoFaces, Somebody, SuggestedFaces,
};
pub use photos::{Photo, PhotoDetails, PhotoPlace, PhotoScope, Picture, PictureSize};
pub use problem::Problem;
pub use search::{
    FoundText, LibraryPart, MediaKind, PictureSearch, Search, SearchOffers, SearchPlace, SearchResults, TextPart,
    TextSource,
};

mod albums;
mod backup;
mod edits;
mod people;
mod photos;
mod problem;
mod search;

uniffi::setup_scaffolding!();

/// Keeps the tokens of accounts, in the keychain of the device.
#[uniffi::export(with_foreign)]
pub trait Vault: Send + Sync {
    fn load(&self, account: String) -> Result<Option<String>, VaultError>;
    fn save(&self, account: String, secret: String) -> Result<(), VaultError>;
    fn delete(&self, account: String) -> Result<(), VaultError>;
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum VaultError {
    #[error("{details}")]
    Failed { details: String },
}

/// What Swift throws beside the errors it declares.
impl From<uniffi::UnexpectedUniFFICallbackError> for VaultError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { details: error.reason }
    }
}

/// Hears of what happens in the library, on one of its threads.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    fn heard(&self, event: Event);
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Event {
    /// Signed in or out, or the server signed the device out.
    AccountChanged,
    /// Whatever shows photos reads them again.
    LibraryChanged,
    RefreshStarted,
    RefreshFinished,
    RefreshFailed {
        problem: Problem,
    },
    /// The server refused a change, so it was taken back here.
    ChangeRefused {
        problem: Problem,
    },
    /// What is in an open album was read from the server, or could not be.
    AlbumRead {
        album: String,
        problem: Option<Problem>,
    },
    /// The presets of the user are others than before.
    PresetsChanged,
}

/// Shows the page to sign in on.
#[uniffi::export(with_foreign)]
pub trait Browser: Send + Sync {
    fn show(&self, page: String);
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Account {
    pub server: String,
    pub name: String,
    pub username: String,
    /// The server signed the device out. What is stored stays until someone signs in again or removes the account.
    pub is_expired: bool,
}

impl From<elea_library::Account> for Account {
    fn from(account: elea_library::Account) -> Self {
        Self { server: account.server, name: account.user_name, username: account.login, is_expired: account.expired }
    }
}

/// The library of the account on this device.
#[derive(Debug, uniffi::Object)]
pub struct Engine {
    library: Arc<Library>,
}

#[uniffi::export]
impl Engine {
    /// Opens what is stored in the folder `data`, with pictures in `cache`, which the system may empty.
    #[uniffi::constructor]
    pub fn open(
        data: String,
        cache: String,
        vault: Arc<dyn Vault>,
        listener: Arc<dyn Listener>,
    ) -> Result<Self, Problem> {
        let paths = Paths { data: data.into(), cache: cache.into() };
        let events = Box::new(move |event| {
            if let Some(event) = told(event) {
                listener.heard(event);
            }
        });
        let library =
            Library::open(paths, Box::new(Keychain(vault)), events).map_err(|error| Problem::of(&error, ""))?;
        Ok(Self { library: Arc::new(library) })
    }

    pub fn account(&self) -> Option<Account> {
        self.library.account().map(Account::from)
    }

    /// Whether somebody can sign in at `server`, the address as they typed it.
    pub fn check_server(&self, server: String) -> Result<(), Problem> {
        let info = self.library.server_info(&server).map_err(|error| Problem::of(&error, &server))?;
        if info.needs_setup { Err(Problem::NeedsSetup) } else { Ok(()) }
    }

    /// Signs the device in as `device`, the name the server lists it under.
    pub fn sign_in(&self, server: String, username: String, password: String, device: String) -> Result<(), Problem> {
        self.library
            .sign_in_elea(&server, &username, &password, &device)
            .map(drop)
            .map_err(|error| Problem::of(&error, &server))
    }

    /// Signs the device in on a page of the server, which ends on one that says `done`, or `refused` to a visit nobody
    /// waits for. Takes as long as the user does.
    pub fn sign_in_with_browser(
        &self,
        server: String,
        device: String,
        done: String,
        refused: String,
        browser: Arc<dyn Browser>,
    ) -> Result<(), Problem> {
        let open = |page: &str| browser.show(page.to_owned());
        self.library
            .sign_in_elea_with_browser(&server, &device, &BrowserPages { done, refused }, open)
            .map(drop)
            .map_err(|error| Problem::of(&error, &server))
    }

    /// Ends a sign-in that waits for the browser; it fails with [`Problem::Cancelled`].
    pub fn cancel_browser_sign_in(&self) {
        self.library.cancel_browser_sign_in();
    }

    /// Signs the device out and forgets what is stored for the account. Fails when the server has to hear of it and
    /// cannot; then everything stays.
    pub fn sign_out(&self) -> Result<(), Problem> {
        let server = self.library.account().map(|account| account.server).unwrap_or_default();
        self.library.sign_out().map_err(|error| Problem::of(&error, &server))
    }

    /// Brings the library up to date in the background.
    pub fn refresh(&self) {
        self.library.refresh();
    }

    /// How many changes the server has yet to hear of.
    pub fn unsent_changes(&self) -> Result<u32, Problem> {
        self.library.queue().map(|queue| queue.pending).map_err(|error| Problem::of(&error, ""))
    }
}

/// What the app hears of an event; nothing of those it shows nothing for yet.
fn told(event: LibraryEvent) -> Option<Event> {
    match event {
        LibraryEvent::AccountChanged => Some(Event::AccountChanged),
        LibraryEvent::Changed => Some(Event::LibraryChanged),
        LibraryEvent::RefreshStarted => Some(Event::RefreshStarted),
        LibraryEvent::RefreshFinished => Some(Event::RefreshFinished),
        LibraryEvent::RefreshFailed(kind, details) => {
            Some(Event::RefreshFailed { problem: Problem::of_kind(kind, details, "") })
        }
        LibraryEvent::ChangeFailed(kind, details) => {
            Some(Event::ChangeRefused { problem: Problem::of_kind(kind, details, "") })
        }
        LibraryEvent::AlbumRead(album, problem) => Some(Event::AlbumRead {
            album,
            problem: problem.map(|(kind, details)| Problem::of_kind(kind, details, "")),
        }),
        LibraryEvent::PresetsChanged => Some(Event::PresetsChanged),
        _ => None,
    }
}

/// The [`Vault`] as the library asks for it.
struct Keychain(Arc<dyn Vault>);

impl std::fmt::Debug for Keychain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keychain")
    }
}

impl Secrets for Keychain {
    fn load(&self, account: &str) -> elea_library::Result<Option<String>> {
        self.0.load(account.to_owned()).map_err(failed)
    }

    fn save(&self, account: &str, secret: &str) -> elea_library::Result<()> {
        self.0.save(account.to_owned(), secret.to_owned()).map_err(failed)
    }

    fn delete(&self, account: &str) -> elea_library::Result<()> {
        self.0.delete(account.to_owned()).map_err(failed)
    }
}

fn failed(error: VaultError) -> elea_library::Error {
    elea_library::Error::Keyring(error.to_string())
}

#[cfg(test)]
mod tests;
