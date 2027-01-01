use elea_library::{AlbumEntry, AssetRow, Details, ImageSize, Library, Rendition, Scope, VideoExtent, flags};

use crate::{Engine, Guess, Problem};

/// Where photos are shown together.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PhotoScope {
    /// The timeline, the latest first.
    Library,
    /// An album, in its order.
    Album { id: String },
    /// What a search found, by its [`Engine::search_id`]: the best match first, and without a text the newest.
    Search { id: String },
    /// Those that show a person, the latest first.
    Person { id: String },
}

impl From<PhotoScope> for Scope {
    fn from(scope: PhotoScope) -> Self {
        match scope {
            PhotoScope::Library => Self::Library,
            PhotoScope::Album { id } => Self::Album(id),
            PhotoScope::Search { id } => Self::Search(id),
            PhotoScope::Person { id } => Self::Person(id),
        }
    }
}

/// One photo or video, as much of it as the timeline needs.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the photo")]
pub struct Photo {
    /// Stays the same for as long as the photo is in the library on this device.
    pub key: i64,
    /// What the clock showed where it was taken, as seconds since 1970 read as UTC.
    pub taken: i64,
    /// Width over height.
    pub ratio: f32,
    /// Its average colour, `0xRRGGBB`.
    pub color: u32,
    /// Changes with what its pictures show.
    pub version: u32,
    pub duration_ms: u32,
    /// How many photos it stands for as the one shown of its stack; 0 when only for itself.
    pub stack: u32,
    pub is_video: bool,
    pub is_live: bool,
    pub is_favorite: bool,
    pub is_shared: bool,
    /// The user sees it through the album it is shown in alone, so there is nothing of it to change.
    pub is_album_only: bool,
    /// The user may take it out of the album it is shown in.
    pub is_removable: bool,
}

impl From<AssetRow> for Photo {
    fn from(row: AssetRow) -> Self {
        let has = |flag: u32| row.flags & flag != 0;
        Self {
            key: row.key,
            taken: row.local_time,
            ratio: row.ratio,
            color: row.color,
            version: row.version,
            duration_ms: row.duration_ms,
            stack: row.stack,
            is_video: has(flags::VIDEO),
            is_live: has(flags::LIVE_PHOTO),
            is_favorite: has(flags::FAVORITE),
            is_shared: has(flags::SHARED),
            is_album_only: has(flags::ALBUM_ONLY),
            is_removable: has(flags::REMOVABLE),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PictureSize {
    /// At most 64 pixels on the long side.
    Tiny,
    /// 512 pixels on the long side.
    Tile,
    /// 2048 pixels on the long side, which fills a screen.
    Screen,
}

impl From<PictureSize> for ImageSize {
    fn from(size: PictureSize) -> Self {
        match size {
            PictureSize::Tiny => Self::Small,
            PictureSize::Tile => Self::Regular,
            PictureSize::Screen => Self::Full,
        }
    }
}

/// A decoded picture in sRGB.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Four bytes each: red, green, blue and opacity.
    pub pixels: Vec<u8>,
    /// The [`Photo::version`] it is of.
    pub version: u32,
    /// It is only the best there is until the one asked for can be had.
    pub stands_in: bool,
}

impl From<Rendition> for Picture {
    fn from(rendition: Rendition) -> Self {
        let Rendition { image, version, stands_in } = rendition;
        Self { width: image.width, height: image.height, pixels: image.pixels, version, stands_in }
    }
}

/// What the server knows of a photo beyond the timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct PhotoDetails {
    /// Missing for what the user sees through an album alone.
    pub file_name: Option<String>,
    /// In bytes.
    pub file_size: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub description: Option<String>,
    pub place: Option<PhotoPlace>,
    /// Who added it to the shared library; missing for what is the user's own alone.
    pub contributor: Option<String>,
    /// Who else added it to the album it was asked for in.
    pub added_to_album_by: Option<String>,
    /// Who the faces nobody named may be.
    pub guesses: Vec<Guess>,
    /// The faces whose frames a user drew.
    pub drawn_faces: Vec<String>,
}

/// Where a photo was taken.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhotoPlace {
    pub city: String,
    /// What it is called in German, where that differs.
    pub german_city: Option<String>,
    pub region: Option<String>,
    pub german_region: Option<String>,
    /// Its ISO 3166 code.
    pub country: Option<String>,
}

/// The make of a camera is part of the model's name with some and not with others.
fn camera(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model)) if model.to_lowercase().starts_with(&make.to_lowercase()) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => model.or(make),
    }
}

fn shown(details: Details, contributor: Option<String>) -> PhotoDetails {
    let Details { asset, german_place, suggestions, drawn, .. } = details;
    let (german_city, german_region) = german_place.map(|place| (place.city, place.region)).unzip();
    let place = asset.city.map(|city| PhotoPlace {
        city,
        german_city,
        region: asset.state,
        german_region: german_region.flatten(),
        country: asset.country_code,
    });
    PhotoDetails {
        file_name: Some(asset.file_name),
        file_size: asset.file_size,
        width: asset.width,
        height: asset.height,
        camera: camera(asset.camera_make, asset.camera_model),
        lens: asset.lens_model,
        description: asset.description,
        place,
        contributor,
        added_to_album_by: None,
        guesses: suggestions
            .into_iter()
            .map(|guess| Guess { face: guess.face, person: guess.person, name: guess.name })
            .collect(),
        drawn_faces: drawn,
    }
}

/// What an album says of a photo that is in none of the user's libraries.
fn seen(entry: AlbumEntry) -> PhotoDetails {
    let (width, height) = entry.size.unzip();
    PhotoDetails { width, height, added_to_album_by: entry.added_by, ..PhotoDetails::default() }
}

impl Engine {
    pub(crate) fn ask<T>(&self, question: impl FnOnce(&Library) -> elea_library::Result<T>) -> Result<T, Problem> {
        question(&self.library).map_err(|error| {
            let server = self.library.account().map(|account| account.server).unwrap_or_default();
            Problem::of(&error, &server)
        })
    }
}

#[uniffi::export]
impl Engine {
    /// The photos and videos there, in their order.
    pub fn photos(&self, scope: PhotoScope) -> Result<Vec<Photo>, Problem> {
        let rows = self.ask(|library| library.timeline(&scope.into()))?;
        Ok(rows.into_iter().map(Photo::from).collect())
    }

    /// The picture of a photo if this device has it, or else the best it has; nothing without any.
    pub fn kept_picture(&self, key: i64, size: PictureSize) -> Result<Option<Picture>, Problem> {
        self.ask(|library| match library.kept_image(key, size.into()) {
            Err(elea_library::Error::NotKept) => Ok(None),
            kept => kept.map(|kept| Some(kept.into())),
        })
    }

    /// The picture of a photo, from the server unless this device has it.
    pub fn picture(&self, key: i64, size: PictureSize) -> Result<Picture, Problem> {
        self.ask(|library| library.image(key, size.into())).map(Picture::from)
    }

    /// What is known of a photo, and in the `album` it is shown in of how it came there.
    pub fn details(&self, key: i64, album: Option<String>) -> Result<PhotoDetails, Problem> {
        self.ask(|library| {
            let entry = album.map(|album| library.album_entry(&album, key)).transpose()?.flatten();
            let added_to_album_by = match entry {
                Some(entry) if entry.is_album_only => return Ok(seen(entry)),
                entry => entry.and_then(|entry| entry.added_by),
            };
            let origin = library.origin(key)?;
            let contributor = origin.filter(|origin| origin.shared).and_then(|origin| origin.contributor);
            Ok(PhotoDetails { added_to_album_by, ..shown(library.details(key)?, contributor) })
        })
    }

    /// Names the codecs the device plays, `h264,hevc` and the like; the server converts videos in others.
    pub fn set_video_codecs(&self, codecs: String) {
        self.library.set_video_codecs(&codecs);
    }

    /// Where a player finds the video, on this device. Each player needs an address of its own.
    pub fn video_address(&self, key: i64) -> Result<String, Problem> {
        self.ask(|library| library.video_url(key, false, VideoExtent::default()))
    }

    /// Where a player finds the motion of a Live Photo; nothing for other photos.
    pub fn motion_address(&self, key: i64) -> Result<Option<String>, Problem> {
        self.ask(|library| library.live_video_url(key))
    }

    /// Shows at once and reaches the server when it can.
    pub fn set_favorite(&self, keys: Vec<i64>, is_favorite: bool) -> Result<(), Problem> {
        self.ask(|library| library.set_favorite(&keys, is_favorite))
    }

    /// These photos and what else their stacks have where they are shown.
    pub fn with_stacks(&self, keys: Vec<i64>, scope: PhotoScope) -> Result<Vec<i64>, Problem> {
        self.ask(|library| library.with_stacks(&scope.into(), &keys))
    }

    /// Moves photos to the trash, from where they can be brought back. Shows at once and reaches the server when it can.
    pub fn trash(&self, keys: Vec<i64>) -> Result<(), Problem> {
        self.ask(|library| library.trash(&keys))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_named_with_its_make_once() {
        let named = |make: Option<&str>, model: Option<&str>| camera(make.map(Into::into), model.map(Into::into));
        assert_eq!(named(Some("Apple"), Some("iPhone 18 Pro")).as_deref(), Some("Apple iPhone 18 Pro"));
        assert_eq!(named(Some("Canon"), Some("Canon EOS R5")).as_deref(), Some("Canon EOS R5"));
        assert_eq!(named(Some("NIKON"), Some("Nikon Z 8")).as_deref(), Some("Nikon Z 8"));
        assert_eq!(named(Some("Leica"), None).as_deref(), Some("Leica"));
        assert_eq!(named(None, None), None);
    }
}
