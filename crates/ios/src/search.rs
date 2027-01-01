use elea_library::{AssetKind, KeywordsMatch, LibraryFilter, PhotoCollection, PhotoSearch, SearchFilters};
use time::Date;
use uuid::Uuid;

use crate::{Engine, PhotoPlace, Picture, Problem};

/// Which libraries are looked through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LibraryPart {
    All,
    Personal,
    Shared,
}

impl From<LibraryPart> for LibraryFilter {
    fn from(part: LibraryPart) -> Self {
        match part {
            LibraryPart::All => Self::All,
            LibraryPart::Personal => Self::Personal,
            LibraryPart::Shared => Self::Shared,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MediaKind {
    Photo,
    Video,
}

/// What photos can belong to by what is known of them.
#[uniffi::remote(Enum)]
pub enum PhotoCollection {
    RecentlyAdded,
    RecentlyEdited,
    TakenByMe,
    Videos,
    LivePhotos,
    Selfies,
    Panoramas,
    Bursts,
    Screenshots,
    Raw,
    Documents,
    Receipts,
    Handwriting,
    Illustrations,
    QrCodes,
}

/// What to search for. Without a text it is whatever passes the filters, the newest first.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "each is a filter of its own")]
pub struct Search {
    /// At most 300 characters.
    pub text: String,
    pub library: LibraryPart,
    /// What is in the archive instead of what the timeline shows.
    pub is_archived: bool,
    pub is_favorite: bool,
    pub kind: Option<MediaKind>,
    /// The id of a [`SearchPlace`].
    pub place: Option<u32>,
    /// The ids of people who are all to be seen, at most 10.
    pub people: Vec<String>,
    /// The first and the last day, counted from 1 January 1970.
    pub from: Option<i32>,
    pub to: Option<i32>,
    pub collection: Option<PhotoCollection>,
    /// At least so many, from 1 to 5.
    pub stars: Option<u8>,
    /// Without any, which goes before `stars`.
    pub is_unrated: bool,
    /// At most 10.
    pub keywords: Vec<String>,
    /// One of the keywords is enough.
    pub is_any_keyword: bool,
}

/// The Julian day of 1 January 1970.
const EPOCH: i32 = 2_440_588;

impl TryFrom<Search> for PhotoSearch {
    type Error = Problem;

    fn try_from(search: Search) -> Result<Self, Problem> {
        let failed = |what: &str| Problem::Failed { details: format!("the search names {what} there cannot be") };
        let day = |day: Option<i32>| {
            day.map(|day| {
                day.checked_add(EPOCH).and_then(|day| Date::from_julian_day(day).ok()).ok_or_else(|| failed("a day"))
            })
            .transpose()
        };
        let people = search.people.iter().map(|id| id.parse::<Uuid>().map_err(|_| failed("a person")));
        Ok(Self {
            filters: SearchFilters {
                library: search.library.into(),
                archived: search.is_archived,
                favorites: search.is_favorite,
                kind: search.kind.map(|kind| match kind {
                    MediaKind::Photo => AssetKind::Image,
                    MediaKind::Video => AssetKind::Video,
                }),
                place: search.place,
                people: people.collect::<Result<_, _>>()?,
                from: day(search.from)?,
                to: day(search.to)?,
                collection: search.collection,
                rating: search.stars.filter(|_| !search.is_unrated),
                unrated: search.is_unrated,
                keywords: search.keywords,
                keywords_match: if search.is_any_keyword { KeywordsMatch::Any } else { KeywordsMatch::All },
            },
            text: search.text,
        })
    }
}

/// Whether what the photos show was searched, or only what is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PictureSearch {
    Searched,
    Disabled,
    NotReady,
    Unavailable,
}

impl From<elea_library::PictureSearch> for PictureSearch {
    fn from(search: elea_library::PictureSearch) -> Self {
        match search {
            elea_library::PictureSearch::Searched => Self::Searched,
            elea_library::PictureSearch::Disabled => Self::Disabled,
            elea_library::PictureSearch::NotReady => Self::NotReady,
            elea_library::PictureSearch::Unavailable => Self::Unavailable,
        }
    }
}

/// Where a text that was found stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TextSource {
    Caption,
    FileName,
    /// It is written in the photo.
    Photo,
    Camera,
    Keyword,
}

/// A piece of a text, which goes on with the next one.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TextPart {
    pub text: String,
    /// It is what was looked for.
    pub is_found: bool,
}

/// A row of text a photo was found by.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FoundText {
    pub key: i64,
    pub source: TextSource,
    pub parts: Vec<TextPart>,
}

/// What a search tells beside the photos themselves, which are in [`crate::PhotoScope::Search`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchResults {
    /// How many there are in all.
    pub total: u32,
    pub texts: Vec<FoundText>,
    pub pictures: PictureSearch,
}

impl From<elea_library::Found> for SearchResults {
    fn from(found: elea_library::Found) -> Self {
        let parts = |parts: Vec<elea_library::FoundPart>| {
            parts.into_iter().map(|part| TextPart { text: part.text, is_found: part.found }).collect()
        };
        let texts = found.notes.into_iter().flat_map(|note| {
            let rows = note.rows.into_iter().map(|row| {
                let source = match row.source {
                    elea_library::FoundIn::Caption => TextSource::Caption,
                    elea_library::FoundIn::FileName => TextSource::FileName,
                    elea_library::FoundIn::Photo => TextSource::Photo,
                    elea_library::FoundIn::Camera => TextSource::Camera,
                };
                (source, row.parts)
            });
            let keyword = (!note.keyword.is_empty()).then_some((TextSource::Keyword, note.keyword));
            let key = note.key;
            rows.chain(keyword).map(move |(source, row)| FoundText { key, source, parts: parts(row) })
        });
        Self { total: found.total, texts: texts.collect(), pictures: found.pictures.into() }
    }
}

/// Which filters there are to choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the library")]
pub struct SearchOffers {
    pub has_shared_library: bool,
    /// It is known of each photo to which collections it belongs.
    pub has_collections: bool,
    /// The server recognises documents, receipts and the like.
    pub has_contents: bool,
    /// The server searches by stars and keywords.
    pub has_labels: bool,
}

/// Somebody in the photos.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Person {
    pub id: String,
    /// Empty until someone names them.
    pub name: String,
    pub is_shared: bool,
    pub count: u32,
    /// What [`Engine::face`] shows them by.
    pub face: Option<String>,
}

/// A place something was taken at.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchPlace {
    pub id: u32,
    pub place: PhotoPlace,
    pub count: u32,
}

#[uniffi::export]
impl Engine {
    /// What tells the search apart, for the other calls about it. The same one has the same.
    pub fn search_id(&self, search: Search) -> Result<String, Problem> {
        PhotoSearch::try_from(search).map(|search| search.id())
    }

    /// Asks the server for the `wanted` best results, or all when there are fewer, in place of those of before. Without
    /// a text there is nothing to ask: what passes the filters is known here.
    pub fn search(&self, id: String, wanted: u32) -> Result<SearchResults, Problem> {
        // The model of an Elea server reads any language.
        self.ask(|library| library.search(&id, "", wanted)).map(SearchResults::from)
    }

    /// How many of the results are not on this device yet; [`Engine::refresh`] brings them.
    pub fn unknown_results(&self, id: String) -> Result<u32, Problem> {
        self.ask(|library| library.unknown_results(&id))
    }

    pub fn search_offers(&self) -> Result<SearchOffers, Problem> {
        self.ask(|library| {
            let collections = library.knows_collections()?;
            Ok(SearchOffers {
                has_shared_library: library.has_shared_library()?,
                has_collections: collections.is_some(),
                has_contents: collections.unwrap_or(false),
                has_labels: library.account().is_some_and(|account| account.filters_labels()),
            })
        })
    }

    /// Those in the photos, favourites and those with a name first, without the hidden ones.
    pub fn people(&self, library: LibraryPart) -> Result<Vec<Person>, Problem> {
        let people = self.ask(elea_library::Library::people)?.into_iter().filter(|person| {
            !person.hidden
                && match library {
                    LibraryPart::All => true,
                    LibraryPart::Personal => !person.shared,
                    LibraryPart::Shared => person.shared,
                }
        });
        let people = people.map(|person| Person {
            id: person.id,
            name: person.name,
            is_shared: person.shared,
            count: person.count,
            face: person.cover,
        });
        Ok(people.collect())
    }

    /// The picture of a face, from the server unless this device has it.
    pub fn face(&self, id: String) -> Result<Picture, Problem> {
        self.ask(|library| {
            let version = library.face_version(&id)?;
            let image = library.face(&id)?;
            Ok(Picture { width: image.width, height: image.height, pixels: image.pixels, version, stands_in: false })
        })
    }

    /// Where the photos were taken, the place with the most first.
    pub fn places(&self, library: LibraryPart) -> Result<Vec<SearchPlace>, Problem> {
        let places = self.ask(|known| known.search_places(library.into()))?.into_iter().map(|place| {
            let (german_city, german_region) = place.german.map(|names| (names.city, names.region)).unzip();
            let names = PhotoPlace {
                city: place.names.city,
                german_city,
                region: place.names.region,
                german_region: german_region.flatten(),
                country: place.country_code,
            };
            SearchPlace { id: place.id, place: names, count: place.count }
        });
        Ok(places.collect())
    }

    /// Those of the photos, the most common first.
    pub fn keywords(&self) -> Result<Vec<String>, Problem> {
        self.ask(elea_library::Library::keywords)
    }
}
