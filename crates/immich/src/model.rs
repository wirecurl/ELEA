use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::Error;

/// The secret that authenticates every request. Its `Debug` output never shows the key.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn new(key: impl Into<String>) -> Result<Self, Error> {
        let key = key.into().trim().to_owned();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err(Error::Malformed("the API key is empty or contains invalid characters".into()));
        }
        Ok(Self(key))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(..)")
    }
}

/// Whether the client may change anything on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    /// Every request that is not a `GET` is refused before it is sent.
    ReadOnly,
}

/// What the server has turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct ServerFeatures {
    /// Without a trash the server deletes trashed assets for good at its next cleanup.
    pub trash: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub struct ServerVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl fmt::Display for ServerVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "UserDto")]
pub struct User {
    pub id: String,
    pub name: String,
    pub email: String,
    /// The colour Immich gives the user's initials, such as "purple"; may be empty.
    pub avatar_color: String,
    /// Changes whenever the profile picture does; `None` without one.
    pub picture: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserDto {
    id: String,
    name: String,
    email: String,
    #[serde(default)]
    avatar_color: String,
    #[serde(default)]
    profile_image_path: String,
    #[serde(default)]
    profile_changed_at: String,
}

impl From<UserDto> for User {
    fn from(dto: UserDto) -> Self {
        Self {
            id: dto.id,
            name: dto.name,
            email: dto.email,
            avatar_color: dto.avatar_color,
            picture: (!dto.profile_image_path.is_empty()).then_some(dto.profile_changed_at),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Timeline,
    Archive,
    Hidden,
    Locked,
    /// A visibility added by a newer server; such assets are not shown.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl Visibility {
    fn as_query(self) -> Option<&'static str> {
        match self {
            Self::Timeline => Some("timeline"),
            Self::Archive => Some("archive"),
            Self::Hidden => Some("hidden"),
            Self::Locked => Some("locked"),
            Self::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssetKind {
    Image,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}

impl Location {
    fn new(latitude: Option<f64>, longitude: Option<f64>) -> Option<Self> {
        let (latitude, longitude) = (latitude?, longitude?);
        let valid = (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude);
        valid.then_some(Self { latitude, longitude })
    }
}

/// A month of the timeline, as the server groups it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeBucket {
    /// First day of the month, `2026-12-01`.
    pub month: Date,
    pub count: u32,
}

/// Which assets a timeline request covers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BucketFilter {
    pub visibility: Option<Visibility>,
    pub album_id: Option<String>,
    pub person_id: Option<String>,
    pub is_favorite: Option<bool>,
    pub is_trashed: Option<bool>,
}

impl BucketFilter {
    pub(crate) fn query(&self) -> Vec<(&'static str, String)> {
        let mut query = vec![("withCoordinates", "true".to_owned())];
        if let Some(visibility) = self.visibility.and_then(Visibility::as_query) {
            query.push(("visibility", visibility.to_owned()));
        }
        if let Some(id) = &self.album_id {
            query.push(("albumId", id.clone()));
        }
        if let Some(id) = &self.person_id {
            query.push(("personId", id.clone()));
        }
        if let Some(favorite) = self.is_favorite {
            query.push(("isFavorite", favorite.to_string()));
        }
        if let Some(trashed) = self.is_trashed {
            query.push(("isTrashed", trashed.to_string()));
        }
        query
    }
}

/// An asset as the timeline sees it: enough to lay it out, draw its placeholder and label it.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineAsset {
    pub id: String,
    pub owner_id: String,
    /// When the photo was taken.
    pub taken_at: Timestamp,
    /// Offset of the local time where it was taken; local time is `taken_at` plus this.
    pub utc_offset_seconds: i32,
    pub uploaded_at: Timestamp,
    /// Width divided by height, as displayed.
    pub ratio: f32,
    pub thumbhash: Option<String>,
    pub kind: AssetKind,
    pub duration_ms: Option<u64>,
    pub is_favorite: bool,
    pub is_trashed: bool,
    pub visibility: Visibility,
    pub live_video_id: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub location: Option<Location>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BucketDto {
    #[serde(rename = "timeBucket")]
    pub month: String,
    pub count: u32,
}

impl TryFrom<BucketDto> for TimeBucket {
    type Error = Error;

    fn try_from(dto: BucketDto) -> Result<Self, Error> {
        let month = Date::from_str(&dto.month)
            .map_err(|error| Error::Malformed(format!("time bucket {:?}: {error}", dto.month)))?;
        Ok(Self { month, count: dto.count })
    }
}

/// One month as the server sends it: one array per field.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BucketColumns {
    id: Vec<String>,
    owner_id: Vec<String>,
    file_created_at: Vec<String>,
    local_offset_hours: Vec<f64>,
    created_at: Vec<String>,
    ratio: Vec<Option<f64>>,
    thumbhash: Vec<Option<String>>,
    is_image: Vec<bool>,
    duration: Vec<Option<u64>>,
    is_favorite: Vec<bool>,
    is_trashed: Vec<bool>,
    visibility: Vec<Visibility>,
    live_photo_video_id: Vec<Option<String>>,
    #[serde(default)]
    city: Vec<Option<String>>,
    #[serde(default)]
    country: Vec<Option<String>>,
    #[serde(default)]
    latitude: Vec<Option<f64>>,
    #[serde(default)]
    longitude: Vec<Option<f64>>,
}

impl BucketColumns {
    pub(crate) fn into_assets(self) -> Result<Vec<TimelineAsset>, Error> {
        let count = self.id.len();
        let required = [
            ("ownerId", self.owner_id.len()),
            ("fileCreatedAt", self.file_created_at.len()),
            ("localOffsetHours", self.local_offset_hours.len()),
            ("createdAt", self.created_at.len()),
            ("ratio", self.ratio.len()),
            ("thumbhash", self.thumbhash.len()),
            ("isImage", self.is_image.len()),
            ("duration", self.duration.len()),
            ("isFavorite", self.is_favorite.len()),
            ("isTrashed", self.is_trashed.len()),
            ("visibility", self.visibility.len()),
            ("livePhotoVideoId", self.live_photo_video_id.len()),
        ];
        let optional = [
            ("city", self.city.len()),
            ("country", self.country.len()),
            ("latitude", self.latitude.len()),
            ("longitude", self.longitude.len()),
        ];
        for (name, len) in required {
            if len != count {
                return Err(Error::Malformed(format!("bucket column {name} has {len} values for {count} assets")));
            }
        }
        for (name, len) in optional {
            if len != 0 && len != count {
                return Err(Error::Malformed(format!("bucket column {name} has {len} values for {count} assets")));
            }
        }

        let optional_at = |column: &[Option<String>], i: usize| column.get(i).cloned().flatten();
        let number_at = |column: &[Option<f64>], i: usize| column.get(i).copied().flatten();
        (0..count)
            .map(|i| {
                let offset_hours = self.local_offset_hours[i];
                if !offset_hours.is_finite() || offset_hours.abs() > 26.0 {
                    return Err(Error::Malformed(format!("offset of {offset_hours} hours")));
                }
                Ok(TimelineAsset {
                    id: self.id[i].clone(),
                    owner_id: self.owner_id[i].clone(),
                    taken_at: parse_utc(&self.file_created_at[i])?,
                    #[expect(clippy::cast_possible_truncation, reason = "bounded to ±26 hours above")]
                    utc_offset_seconds: (offset_hours * 3600.0).round() as i32,
                    uploaded_at: parse_utc(&self.created_at[i])?,
                    ratio: sane_ratio(self.ratio[i]),
                    thumbhash: self.thumbhash[i].clone(),
                    kind: if self.is_image[i] { AssetKind::Image } else { AssetKind::Video },
                    duration_ms: self.duration[i],
                    is_favorite: self.is_favorite[i],
                    is_trashed: self.is_trashed[i],
                    visibility: self.visibility[i],
                    live_video_id: self.live_photo_video_id[i].clone(),
                    city: optional_at(&self.city, i),
                    country: optional_at(&self.country, i),
                    location: Location::new(number_at(&self.latitude, i), number_at(&self.longitude, i)),
                })
            })
            .collect()
    }
}

/// A broken ratio must not break the layout of a whole month, so it falls back to square.
#[expect(clippy::cast_possible_truncation, reason = "clamped to a small range first")]
fn sane_ratio(ratio: Option<f64>) -> f32 {
    match ratio {
        Some(ratio) if ratio.is_finite() && ratio > 0.0 => ratio.clamp(0.01, 100.0) as f32,
        _ => 1.0,
    }
}

/// Parses a server time. The timeline sends UTC times without an offset, other endpoints send
/// RFC 3339.
pub(crate) fn parse_utc(text: &str) -> Result<Timestamp, Error> {
    if let Ok(timestamp) = Timestamp::from_str(text) {
        return Ok(timestamp);
    }
    DateTime::from_str(text)
        .and_then(|civil| TimeZone::UTC.to_timestamp(civil))
        .map_err(|error| Error::Malformed(format!("time {text:?}: {error}")))
}

/// An asset of the account as the metadata search returns it: what an import needs to decide whether to fetch it.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedAsset {
    pub id: String,
    pub owner_id: String,
    /// `None` for the kinds Immich has besides photos and videos.
    pub kind: Option<AssetKind>,
    /// The SHA-1 of the original in base64, as Immich computed it.
    pub checksum: String,
    pub file_name: String,
    /// When the file was made, which stands in for a capture time the file lacks.
    pub file_created_at: Timestamp,
    pub is_favorite: bool,
    pub visibility: Visibility,
    pub description: Option<String>,
    /// 1 to 5 stars.
    pub rating: Option<u8>,
    /// The hidden video of a Live Photo.
    pub live_video_id: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct AssetStatistics {
    pub total: u64,
}

/// One page of the metadata search.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetPage {
    pub assets: Vec<OwnedAsset>,
    /// The page to ask for next; `None` after the last.
    pub next: Option<u32>,
}

#[derive(Deserialize)]
pub(crate) struct SearchDto {
    assets: SearchAssetsDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchAssetsDto {
    items: Vec<OwnedAssetDto>,
    next_page: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnedAssetDto {
    id: String,
    owner_id: String,
    #[serde(rename = "type")]
    kind: String,
    checksum: String,
    original_file_name: String,
    file_created_at: String,
    is_favorite: bool,
    visibility: Visibility,
    exif_info: Option<ExifDto>,
    live_photo_video_id: Option<String>,
}

impl TryFrom<SearchDto> for AssetPage {
    type Error = Error;

    fn try_from(dto: SearchDto) -> Result<Self, Error> {
        let next = dto
            .assets
            .next_page
            .map(|page| page.parse().map_err(|_| Error::Malformed(format!("next page {page:?}"))))
            .transpose()?;
        let assets = dto.assets.items.into_iter().map(OwnedAsset::try_from).collect::<Result<_, _>>()?;
        Ok(Self { assets, next })
    }
}

impl TryFrom<OwnedAssetDto> for OwnedAsset {
    type Error = Error;

    fn try_from(dto: OwnedAssetDto) -> Result<Self, Error> {
        let kind = match dto.kind.as_str() {
            "IMAGE" => Some(AssetKind::Image),
            "VIDEO" => Some(AssetKind::Video),
            _ => None,
        };
        let exif = dto.exif_info.unwrap_or_default();
        Ok(Self {
            id: dto.id,
            owner_id: dto.owner_id,
            kind,
            checksum: dto.checksum,
            file_name: dto.original_file_name,
            file_created_at: parse_utc(&dto.file_created_at)?,
            is_favorite: dto.is_favorite,
            visibility: dto.visibility,
            description: exif.description.filter(|text| !text.trim().is_empty()),
            // Older servers have -1 for photos that were sorted out and 0 for those without stars.
            rating: exif.rating.and_then(|stars| u8::try_from(stars).ok()).filter(|stars| (1..=5).contains(stars)),
            live_video_id: dto.live_photo_video_id,
        })
    }
}

/// What the server knows about one asset beyond the timeline: file, camera and people.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetDetails {
    pub id: String,
    pub file_name: String,
    pub mime_type: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub file_size: Option<u64>,
    pub description: Option<String>,
    pub rating: Option<i8>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub f_number: Option<f64>,
    pub exposure_time: Option<String>,
    pub iso: Option<u32>,
    pub focal_length: Option<f64>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    /// The country as its ISO 3166 code, as an Elea server sends it instead of the name; Immich does not.
    pub country_code: Option<String>,
    pub location: Option<Location>,
    pub time_zone: Option<String>,
    pub people: Vec<PersonRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRef {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssetDto {
    id: String,
    original_file_name: String,
    original_mime_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    exif_info: Option<ExifDto>,
    #[serde(default)]
    people: Vec<PersonDto>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ExifDto {
    city: Option<String>,
    state: Option<String>,
    country: Option<String>,
    description: Option<String>,
    exposure_time: Option<String>,
    f_number: Option<f64>,
    file_size_in_byte: Option<u64>,
    focal_length: Option<f64>,
    iso: Option<u32>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    lens_model: Option<String>,
    make: Option<String>,
    model: Option<String>,
    rating: Option<i8>,
    time_zone: Option<String>,
}

impl From<AssetDto> for AssetDetails {
    fn from(dto: AssetDto) -> Self {
        let exif = dto.exif_info.unwrap_or_default();
        let non_empty = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
        Self {
            id: dto.id,
            file_name: dto.original_file_name,
            mime_type: dto.original_mime_type,
            width: dto.width,
            height: dto.height,
            file_size: exif.file_size_in_byte,
            description: non_empty(exif.description),
            rating: exif.rating,
            camera_make: non_empty(exif.make),
            camera_model: non_empty(exif.model),
            lens_model: non_empty(exif.lens_model),
            f_number: exif.f_number,
            exposure_time: non_empty(exif.exposure_time),
            iso: exif.iso,
            focal_length: exif.focal_length,
            city: non_empty(exif.city),
            state: non_empty(exif.state),
            country: non_empty(exif.country),
            country_code: None,
            location: Location::new(exif.latitude, exif.longitude),
            time_zone: non_empty(exif.time_zone),
            people: dto
                .people
                .into_iter()
                .filter(|person| !person.is_hidden)
                .map(|person| PersonRef { id: person.id, name: person.name })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub description: String,
    pub cover_asset_id: Option<String>,
    pub asset_count: u32,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    pub updated_at: Timestamp,
    pub shared: bool,
    /// The account that owns the album, as opposed to those it is shared with.
    pub owner_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlbumDto {
    id: String,
    album_name: String,
    description: String,
    album_thumbnail_asset_id: Option<String>,
    asset_count: u32,
    start_date: Option<String>,
    end_date: Option<String>,
    updated_at: String,
    shared: bool,
    album_users: Vec<AlbumUserDto>,
}

#[derive(Deserialize)]
struct AlbumUserDto {
    user: AlbumUserRefDto,
    role: String,
}

#[derive(Deserialize)]
struct AlbumUserRefDto {
    id: String,
}

impl TryFrom<AlbumDto> for Album {
    type Error = Error;

    fn try_from(dto: AlbumDto) -> Result<Self, Error> {
        Ok(Self {
            id: dto.id,
            name: dto.album_name,
            description: dto.description,
            cover_asset_id: dto.album_thumbnail_asset_id,
            asset_count: dto.asset_count,
            start: dto.start_date.as_deref().map(parse_utc).transpose()?,
            end: dto.end_date.as_deref().map(parse_utc).transpose()?,
            updated_at: parse_utc(&dto.updated_at)?,
            shared: dto.shared,
            owner_id: dto.album_users.into_iter().find(|member| member.role == "owner").map(|member| member.user.id),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub is_hidden: bool,
    pub is_favorite: bool,
    pub birth_date: Option<Date>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PersonDto {
    id: String,
    name: String,
    is_hidden: bool,
    #[serde(default)]
    is_favorite: bool,
    birth_date: Option<String>,
}

impl TryFrom<PersonDto> for Person {
    type Error = Error;

    fn try_from(dto: PersonDto) -> Result<Self, Error> {
        let birth_date = dto
            .birth_date
            .as_deref()
            .map(|text| Date::from_str(text).map_err(|error| Error::Malformed(format!("birth date {text:?}: {error}"))))
            .transpose()?;
        Ok(Self { id: dto.id, name: dto.name, is_hidden: dto.is_hidden, is_favorite: dto.is_favorite, birth_date })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PeoplePageDto {
    pub people: Vec<PersonDto>,
    #[serde(default)]
    pub has_next_page: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    OnThisDay,
    Birthday,
    #[serde(other)]
    Other,
}

/// A memory the server put together, such as "On this day" a number of years ago.
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub id: String,
    pub kind: MemoryKind,
    pub memory_at: Timestamp,
    pub year: i32,
    pub person_name: Option<String>,
    pub asset_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MemoryDto {
    id: String,
    #[serde(rename = "type")]
    kind: MemoryKind,
    memory_at: String,
    data: MemoryDataDto,
    assets: Vec<MemoryAssetDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemoryDataDto {
    year: i32,
    person_name: Option<String>,
}

#[derive(Deserialize)]
struct MemoryAssetDto {
    id: String,
}

impl TryFrom<MemoryDto> for Memory {
    type Error = Error;

    fn try_from(dto: MemoryDto) -> Result<Self, Error> {
        Ok(Self {
            id: dto.id,
            kind: dto.kind,
            memory_at: parse_utc(&dto.memory_at)?,
            year: dto.data.year,
            person_name: dto.data.person_name,
            asset_ids: dto.assets.into_iter().map(|asset| asset.id).collect(),
        })
    }
}

/// The two sizes the server renders for display; originals are downloaded separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaSize {
    /// About 250 pixels on the short side, WebP.
    Thumbnail,
    /// About 1440 pixels on the long side, JPEG or WebP.
    Preview,
}

impl MediaSize {
    pub(crate) fn as_query(self) -> &'static str {
        match self {
            Self::Thumbnail => "thumbnail",
            Self::Preview => "preview",
        }
    }
}

/// Fields of one or more assets to change; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetChanges {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_favorite: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_never_shows_up_in_debug_output() {
        let key = ApiKey::new("secret-value").expect("valid key");
        assert_eq!(format!("{key:?}"), "ApiKey(..)");
        assert!(ApiKey::new("  ").is_err());
        assert!(ApiKey::new("with space").is_err());
    }

    #[test]
    fn parses_times_with_and_without_an_offset() {
        let expected = Timestamp::from_str("2026-11-25T14:44:05Z").expect("timestamp");
        assert_eq!(parse_utc("2026-11-25T14:44:05").expect("naive"), expected);
        assert_eq!(parse_utc("2026-11-25T15:44:05+01:00").expect("offset"), expected);
        assert_eq!(parse_utc("2026-11-25T14:44:05.000Z").expect("zulu"), expected);
        assert!(parse_utc("yesterday").is_err());
    }

    #[test]
    fn broken_ratios_fall_back_to_square() {
        assert!((sane_ratio(Some(0.75)) - 0.75).abs() < f32::EPSILON);
        for broken in [None, Some(0.0), Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
            assert!((sane_ratio(broken) - 1.0).abs() < f32::EPSILON, "{broken:?}");
        }
        assert!((sane_ratio(Some(1e9)) - 100.0).abs() < f32::EPSILON);
    }

    #[test]
    fn locations_outside_the_globe_are_dropped() {
        assert!(Location::new(Some(48.7), Some(9.3)).is_some());
        assert!(Location::new(Some(91.0), Some(9.3)).is_none());
        assert!(Location::new(Some(48.7), None).is_none());
    }

    #[test]
    fn bucket_filter_always_asks_for_coordinates() {
        let filter = BucketFilter { album_id: Some("a".into()), is_trashed: Some(true), ..BucketFilter::default() };
        assert_eq!(
            filter.query(),
            vec![("withCoordinates", "true".into()), ("albumId", "a".into()), ("isTrashed", "true".into())]
        );
    }
}
