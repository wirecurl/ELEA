use crate::error::ErrorKind;

/// One asset as the timeline needs it, small enough to hold the whole library in memory.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AssetRow {
    /// Stable local key of the asset; survives refreshes.
    pub key: i64,
    /// Local wall-clock time where the photo was taken, as seconds since 1970 read as UTC.
    pub local_time: i64,
    pub ratio: f32,
    /// Average colour from the thumbhash, `0xRRGGBB`.
    pub color: u32,
    /// Combination of the `flags` constants.
    pub flags: u32,
    pub duration_ms: u32,
}

pub mod flags {
    pub const FAVORITE: u32 = 1;
    pub const VIDEO: u32 = 1 << 1;
    pub const LIVE_PHOTO: u32 = 1 << 2;
    pub const ARCHIVED: u32 = 1 << 3;
    pub const TRASHED: u32 = 1 << 4;
}

/// A part of the library shown as one timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Everything in the timeline: not archived, hidden or trashed.
    Library,
    Favorites,
    Videos,
    /// Newest uploads first, regardless of when they were taken.
    RecentlyAdded,
    Archive,
    Trash,
    Album(String),
    Person(String),
    /// Assets taken in a city, as reverse geocoding named it.
    Place(String),
    /// The assets of a memory in the order the server chose.
    Memory(String),
    /// What the server's search found for a query, best match first.
    Search(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSummary {
    pub id: String,
    pub name: String,
    /// As the server counts, including assets this library does not show.
    pub count: u32,
    /// Key of the cover asset, when it is in the library.
    pub cover: Option<i64>,
    /// Seconds since 1970 of the oldest and the newest asset.
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonSummary {
    pub id: String,
    /// Empty until someone names the person.
    pub name: String,
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaceSummary {
    pub city: String,
    pub country: Option<String>,
    pub count: u32,
    /// Key of the newest asset taken there.
    pub cover: i64,
    /// Where the cover was taken.
    pub location: Option<elea_immich::Location>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryKind {
    OnThisDay,
    Birthday,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySummary {
    pub id: String,
    pub kind: MemoryKind,
    /// The year the photos are from.
    pub year: i32,
    /// When the server shows the memory, as seconds since 1970; for "on this day" memories the
    /// same day of the year as the photos.
    pub shown_at: i64,
    /// Whose birthday a birthday memory is about.
    pub person_name: Option<String>,
    /// Assets of the memory that are in the library.
    pub count: u32,
    pub cover: Option<i64>,
}

/// Changes on their way to the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    /// Changes the server does not have yet.
    pub pending: u32,
    /// Why the oldest of them could not be sent yet, and the details; `None` while nothing holds
    /// them up.
    pub held_up: Option<(ErrorKind, String)>,
}

/// Decoded pixels, RGBA with 8 bits per channel and no padding between rows.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

/// Sizes the UI asks for. Small and regular come from the server's thumbnail, large and full
/// from its preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageSize {
    /// At most 64 pixels on the long side, for dense grids.
    Small,
    /// The thumbnail as the server renders it, about 250 pixels.
    Regular,
    /// At most 768 pixels on the long side, for large tiles.
    Large,
    /// The preview as the server renders it, about 1440 pixels, for the viewer.
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub server: String,
    pub user_name: String,
    pub email: String,
    pub read_only: bool,
    /// The colour Immich gives the user's initials, such as "purple"; may be empty.
    pub avatar_color: String,
    /// Changes whenever the profile picture does; `None` without one.
    pub picture: Option<String>,
    /// Whether trashed assets can be restored. Without a trash the server deletes them for good.
    pub keeps_trash: bool,
}
