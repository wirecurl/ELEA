//! The library as the C++ app sees it. Types are flattened to what `cxx` can carry: options
//! become empty values and scopes a kind with an id.

use std::path::PathBuf;

#[cxx::bridge(namespace = "elea::bridge")]
mod ffi {
    struct AssetRow {
        key: i64,
        local_time: i64,
        ratio: f32,
        color: u32,
        flags: u32,
        duration_ms: u32,
    }

    /// RGBA pixels; empty when there is no image.
    struct Image {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    }

    struct Account {
        signed_in: bool,
        server: String,
        user_name: String,
        email: String,
        read_only: bool,
        /// Immich's colour for the initials, such as "purple"; may be empty.
        avatar_color: String,
        /// Changes with the profile picture; empty without one.
        picture: String,
        /// Without a trash the server deletes trashed assets for good.
        keeps_trash: bool,
    }

    enum ScopeKind {
        Library,
        Favorites,
        Videos,
        RecentlyAdded,
        Archive,
        Trash,
        Album,
        Person,
        Place,
        Memory,
        Search,
    }

    /// `cover` is -1 when the cover is not in the library; `start` and `end` are meaningful only
    /// when `dated`.
    struct AlbumSummary {
        id: String,
        name: String,
        count: u32,
        cover: i64,
        dated: bool,
        start: i64,
        end: i64,
        shared: bool,
    }

    struct PersonSummary {
        id: String,
        name: String,
        favorite: bool,
    }

    struct PlaceSummary {
        city: String,
        /// Empty when unknown.
        country: String,
        count: u32,
        cover: i64,
        has_location: bool,
        latitude: f64,
        longitude: f64,
    }

    enum MemoryKind {
        OnThisDay,
        Birthday,
        Other,
    }

    /// `person_name` is empty unless the memory is about someone; `cover` is -1 without one.
    struct MemorySummary {
        id: String,
        kind: MemoryKind,
        year: i32,
        /// Seconds since 1970.
        shown_at: i64,
        person_name: String,
        count: u32,
        cover: i64,
    }

    /// `id` names the album, person, city or memory, or holds the query of a search; it is ignored
    /// for the other kinds.
    struct Scope {
        kind: ScopeKind,
        id: String,
    }

    enum ImageSize {
        Small,
        Regular,
        Large,
        Full,
    }

    #[repr(u8)]
    enum ErrorKind {
        None,
        Offline,
        InvalidAddress,
        Unauthorized,
        UnsupportedServer,
        ReadOnly,
        Keyring,
        Other,
    }

    /// `account` is meaningful only when `error` is `None`.
    struct SignInResult {
        error: ErrorKind,
        message: String,
        account: Account,
    }

    #[derive(Default)]
    struct PersonRef {
        id: String,
        name: String,
    }

    /// Zero or empty where the server does not know the value; the coordinates are meaningful
    /// only when `has_location`.
    #[derive(Default)]
    struct Details {
        file_name: String,
        mime_type: String,
        width: u32,
        height: u32,
        file_size: u64,
        description: String,
        camera_make: String,
        camera_model: String,
        lens_model: String,
        f_number: f64,
        exposure_time: String,
        iso: u32,
        focal_length: f64,
        city: String,
        state: String,
        country: String,
        has_location: bool,
        latitude: f64,
        longitude: f64,
        people: Vec<PersonRef>,
    }

    /// `details` is meaningful only when `error` is `None`.
    struct DetailsResult {
        error: ErrorKind,
        message: String,
        details: Details,
    }

    /// `path` is where the file went; meaningful only when `error` is `None`.
    struct ExportResult {
        error: ErrorKind,
        message: String,
        path: String,
    }

    /// `error` is `None` when the call succeeded.
    struct Outcome {
        error: ErrorKind,
        message: String,
    }

    /// Changes on their way to the server; `held_up` is `None` while nothing holds them up.
    struct Queue {
        pending: u32,
        held_up: ErrorKind,
        message: String,
    }

    #[repr(u8)]
    enum EventKind {
        Changed,
        RefreshStarted,
        RefreshFinished,
        RefreshFailed,
        AccountChanged,
        QueueChanged,
        ChangeFailed,
    }

    unsafe extern "C++" {
        include!("bridge/events.h");

        type EventSink;
        fn deliver(self: &EventSink, kind: EventKind, error: ErrorKind, message: &str);
    }

    extern "Rust" {
        type Library;

        fn open_library(data: &str, cache: &str, sink: UniquePtr<EventSink>) -> Result<Box<Library>>;
        fn account(self: &Library) -> Account;
        fn sign_in(self: &Library, server: &str, api_key: &str, read_only: bool) -> SignInResult;
        fn sign_out(self: &Library) -> Result<()>;
        fn refresh(self: &Library);
        fn refresh_members(self: &Library, scope: &Scope);
        fn timeline(self: &Library, scope: &Scope) -> Result<Vec<AssetRow>>;
        fn albums(self: &Library) -> Result<Vec<AlbumSummary>>;
        fn people(self: &Library) -> Result<Vec<PersonSummary>>;
        fn places(self: &Library) -> Result<Vec<PlaceSummary>>;
        fn memories(self: &Library) -> Result<Vec<MemorySummary>>;
        fn face(self: &Library, person_id: &str) -> Result<Image>;
        /// The signed-in user's profile picture; fails without one.
        fn picture(self: &Library) -> Result<Image>;
        fn asset_id(self: &Library, key: i64) -> Result<String>;
        /// Blocks on the network.
        fn details(self: &Library, key: i64) -> DetailsResult;
        /// Blocks on the network; the results are read with a search scope.
        fn search(self: &Library, query: &str, language: &str) -> Outcome;
        /// A local address a media player can stream the video from.
        fn video_url(self: &Library, key: i64) -> Result<String>;
        /// As `video_url`, for the motion of a Live Photo; empty for other assets.
        fn live_video_url(self: &Library, key: i64) -> Result<String>;
        /// Blocks on the network and the disk.
        fn export_original(self: &Library, key: i64, directory: &str) -> ExportResult;
        fn queue(self: &Library) -> Result<Queue>;
        // The changes apply to the local library at once and reach the server in the background;
        // the outcome says whether the change was queued.
        fn set_favorite(self: &Library, keys: &[i64], favorite: bool) -> Outcome;
        fn set_archived(self: &Library, keys: &[i64], archived: bool) -> Outcome;
        fn trash(self: &Library, keys: &[i64]) -> Outcome;
        fn restore(self: &Library, keys: &[i64]) -> Outcome;
        /// Only for an action the user confirmed.
        fn delete_permanently(self: &Library, keys: &[i64]) -> Outcome;
        /// Only for an action the user confirmed.
        fn empty_trash(self: &Library) -> Outcome;
        fn add_to_album(self: &Library, album_id: &str, keys: &[i64]) -> Outcome;
        fn remove_from_album(self: &Library, album_id: &str, keys: &[i64]) -> Outcome;
        fn set_description(self: &Library, key: i64, description: &str) -> Outcome;
        /// Empty when the city is unknown.
        fn place(self: &Library, key: i64) -> Result<String>;
        /// Empty when the asset has no thumbhash.
        fn placeholder(self: &Library, key: i64) -> Result<Image>;
        fn image(self: &Library, key: i64, size: ImageSize) -> Result<Image>;
    }
}

// SAFETY: implementations of `EventSink::deliver` are const and must be callable from any thread,
// as documented in `events.h`.
unsafe impl Send for ffi::EventSink {}
// SAFETY: as above.
unsafe impl Sync for ffi::EventSink {}

pub struct Library(elea_library::Library);

fn open_library(data: &str, cache: &str, sink: cxx::UniquePtr<ffi::EventSink>) -> elea_library::Result<Box<Library>> {
    let paths = elea_library::Paths { data: PathBuf::from(data), cache: PathBuf::from(cache) };
    let events: elea_library::EventSink = Box::new(move |event| {
        let Some(sink) = sink.as_ref() else { return };
        let (kind, error, message) = match &event {
            elea_library::Event::Changed => (ffi::EventKind::Changed, ffi::ErrorKind::None, ""),
            elea_library::Event::RefreshStarted => (ffi::EventKind::RefreshStarted, ffi::ErrorKind::None, ""),
            elea_library::Event::RefreshFinished => (ffi::EventKind::RefreshFinished, ffi::ErrorKind::None, ""),
            elea_library::Event::RefreshFailed(kind, message) => {
                (ffi::EventKind::RefreshFailed, error_kind(*kind), message.as_str())
            }
            elea_library::Event::AccountChanged => (ffi::EventKind::AccountChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::QueueChanged => (ffi::EventKind::QueueChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::ChangeFailed(kind, message) => {
                (ffi::EventKind::ChangeFailed, error_kind(*kind), message.as_str())
            }
        };
        sink.deliver(kind, error, message);
    });
    let library = elea_library::Library::open(paths, Box::new(elea_library::SystemSecrets), events)?;
    Ok(Box::new(Library(library)))
}

impl Library {
    fn account(&self) -> ffi::Account {
        account(self.0.account())
    }

    fn sign_in(&self, server: &str, api_key: &str, read_only: bool) -> ffi::SignInResult {
        match self.0.sign_in(server, api_key, read_only) {
            Ok(account) => ffi::SignInResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                account: self::account(Some(account)),
            },
            Err(error) => ffi::SignInResult {
                error: error_kind(error.kind()),
                message: error.to_string(),
                account: self::account(None),
            },
        }
    }

    fn sign_out(&self) -> elea_library::Result<()> {
        self.0.sign_out()
    }

    fn refresh(&self) {
        self.0.refresh();
    }

    fn refresh_members(&self, scope: &ffi::Scope) {
        self.0.refresh_members(&scope.into());
    }

    fn timeline(&self, scope: &ffi::Scope) -> elea_library::Result<Vec<ffi::AssetRow>> {
        Ok(self
            .0
            .timeline(&scope.into())?
            .into_iter()
            .map(|row| ffi::AssetRow {
                key: row.key,
                local_time: row.local_time,
                ratio: row.ratio,
                color: row.color,
                flags: row.flags,
                duration_ms: row.duration_ms,
            })
            .collect())
    }

    fn albums(&self) -> elea_library::Result<Vec<ffi::AlbumSummary>> {
        Ok(self
            .0
            .albums()?
            .into_iter()
            .map(|album| ffi::AlbumSummary {
                id: album.id,
                name: album.name,
                count: album.count,
                cover: album.cover.unwrap_or(-1),
                dated: album.start.is_some() && album.end.is_some(),
                start: album.start.unwrap_or_default(),
                end: album.end.unwrap_or_default(),
                shared: album.shared,
            })
            .collect())
    }

    fn people(&self) -> elea_library::Result<Vec<ffi::PersonSummary>> {
        Ok(self
            .0
            .people()?
            .into_iter()
            .map(|person| ffi::PersonSummary { id: person.id, name: person.name, favorite: person.favorite })
            .collect())
    }

    fn places(&self) -> elea_library::Result<Vec<ffi::PlaceSummary>> {
        Ok(self
            .0
            .places()?
            .into_iter()
            .map(|place| ffi::PlaceSummary {
                city: place.city,
                country: place.country.unwrap_or_default(),
                count: place.count,
                cover: place.cover,
                has_location: place.location.is_some(),
                latitude: place.location.map_or(0.0, |location| location.latitude),
                longitude: place.location.map_or(0.0, |location| location.longitude),
            })
            .collect())
    }

    fn memories(&self) -> elea_library::Result<Vec<ffi::MemorySummary>> {
        Ok(self
            .0
            .memories()?
            .into_iter()
            .map(|memory| ffi::MemorySummary {
                id: memory.id,
                kind: match memory.kind {
                    elea_library::MemoryKind::OnThisDay => ffi::MemoryKind::OnThisDay,
                    elea_library::MemoryKind::Birthday => ffi::MemoryKind::Birthday,
                    elea_library::MemoryKind::Other => ffi::MemoryKind::Other,
                },
                year: memory.year,
                shown_at: memory.shown_at,
                person_name: memory.person_name.unwrap_or_default(),
                count: memory.count,
                cover: memory.cover.unwrap_or(-1),
            })
            .collect())
    }

    fn face(&self, person_id: &str) -> elea_library::Result<ffi::Image> {
        self.0.face(person_id).map(image)
    }

    fn picture(&self) -> elea_library::Result<ffi::Image> {
        self.0.picture().map(image)
    }

    fn asset_id(&self, key: i64) -> elea_library::Result<String> {
        self.0.asset_id(key)
    }

    fn details(&self, key: i64) -> ffi::DetailsResult {
        match self.0.details(key) {
            Ok(details) => ffi::DetailsResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                details: self::details(details),
            },
            Err(error) => ffi::DetailsResult {
                error: error_kind(error.kind()),
                message: error.to_string(),
                details: ffi::Details::default(),
            },
        }
    }

    fn search(&self, query: &str, language: &str) -> ffi::Outcome {
        outcome(self.0.search(query, language))
    }

    fn queue(&self) -> elea_library::Result<ffi::Queue> {
        let queue = self.0.queue()?;
        let (held_up, message) = match queue.held_up {
            Some((kind, message)) => (error_kind(kind), message),
            None => (ffi::ErrorKind::None, String::new()),
        };
        Ok(ffi::Queue { pending: queue.pending, held_up, message })
    }

    fn set_favorite(&self, keys: &[i64], favorite: bool) -> ffi::Outcome {
        outcome(self.0.set_favorite(keys, favorite))
    }

    fn set_archived(&self, keys: &[i64], archived: bool) -> ffi::Outcome {
        outcome(self.0.set_archived(keys, archived))
    }

    fn trash(&self, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.trash(keys))
    }

    fn restore(&self, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.restore(keys))
    }

    fn delete_permanently(&self, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.delete_permanently(keys))
    }

    fn empty_trash(&self) -> ffi::Outcome {
        outcome(self.0.empty_trash())
    }

    fn add_to_album(&self, album_id: &str, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.add_to_album(album_id, keys))
    }

    fn remove_from_album(&self, album_id: &str, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.remove_from_album(album_id, keys))
    }

    fn set_description(&self, key: i64, description: &str) -> ffi::Outcome {
        outcome(self.0.set_description(key, description))
    }

    fn video_url(&self, key: i64) -> elea_library::Result<String> {
        self.0.video_url(key)
    }

    fn live_video_url(&self, key: i64) -> elea_library::Result<String> {
        Ok(self.0.live_video_url(key)?.unwrap_or_default())
    }

    fn export_original(&self, key: i64, directory: &str) -> ffi::ExportResult {
        match self.0.export_original(key, &PathBuf::from(directory)) {
            Ok(path) => ffi::ExportResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                path: path.to_string_lossy().into_owned(),
            },
            Err(error) => {
                ffi::ExportResult { error: error_kind(error.kind()), message: error.to_string(), path: String::new() }
            }
        }
    }

    fn place(&self, key: i64) -> elea_library::Result<String> {
        Ok(self.0.place(key)?.unwrap_or_default())
    }

    fn placeholder(&self, key: i64) -> elea_library::Result<ffi::Image> {
        Ok(self.0.placeholder(key)?.map_or_else(empty_image, image))
    }

    fn image(&self, key: i64, size: ffi::ImageSize) -> elea_library::Result<ffi::Image> {
        let size = match size {
            ffi::ImageSize::Small => elea_library::ImageSize::Small,
            ffi::ImageSize::Large => elea_library::ImageSize::Large,
            ffi::ImageSize::Full => elea_library::ImageSize::Full,
            _ => elea_library::ImageSize::Regular,
        };
        self.0.image(key, size).map(image)
    }
}

impl From<&ffi::Scope> for elea_library::Scope {
    fn from(scope: &ffi::Scope) -> Self {
        match scope.kind {
            ffi::ScopeKind::Favorites => Self::Favorites,
            ffi::ScopeKind::Videos => Self::Videos,
            ffi::ScopeKind::RecentlyAdded => Self::RecentlyAdded,
            ffi::ScopeKind::Archive => Self::Archive,
            ffi::ScopeKind::Trash => Self::Trash,
            ffi::ScopeKind::Album => Self::Album(scope.id.clone()),
            ffi::ScopeKind::Person => Self::Person(scope.id.clone()),
            ffi::ScopeKind::Place => Self::Place(scope.id.clone()),
            ffi::ScopeKind::Memory => Self::Memory(scope.id.clone()),
            ffi::ScopeKind::Search => Self::Search(scope.id.clone()),
            _ => Self::Library,
        }
    }
}

fn account(account: Option<elea_library::Account>) -> ffi::Account {
    match account {
        Some(account) => ffi::Account {
            signed_in: true,
            server: account.server,
            user_name: account.user_name,
            email: account.login,
            read_only: account.read_only,
            avatar_color: account.avatar_color,
            picture: account.picture.unwrap_or_default(),
            keeps_trash: account.keeps_trash,
        },
        None => ffi::Account {
            signed_in: false,
            server: String::new(),
            user_name: String::new(),
            email: String::new(),
            read_only: false,
            avatar_color: String::new(),
            picture: String::new(),
            keeps_trash: false,
        },
    }
}

fn details(details: elea_library::AssetDetails) -> ffi::Details {
    ffi::Details {
        file_name: details.file_name,
        mime_type: details.mime_type.unwrap_or_default(),
        width: details.width.unwrap_or_default(),
        height: details.height.unwrap_or_default(),
        file_size: details.file_size.unwrap_or_default(),
        description: details.description.unwrap_or_default(),
        camera_make: details.camera_make.unwrap_or_default(),
        camera_model: details.camera_model.unwrap_or_default(),
        lens_model: details.lens_model.unwrap_or_default(),
        f_number: details.f_number.unwrap_or_default(),
        exposure_time: details.exposure_time.unwrap_or_default(),
        iso: details.iso.unwrap_or_default(),
        focal_length: details.focal_length.unwrap_or_default(),
        city: details.city.unwrap_or_default(),
        state: details.state.unwrap_or_default(),
        country: details.country.unwrap_or_default(),
        has_location: details.location.is_some(),
        latitude: details.location.map_or(0.0, |location| location.latitude),
        longitude: details.location.map_or(0.0, |location| location.longitude),
        people: details.people.into_iter().map(|person| ffi::PersonRef { id: person.id, name: person.name }).collect(),
    }
}

fn outcome(result: elea_library::Result<()>) -> ffi::Outcome {
    match result {
        Ok(()) => ffi::Outcome { error: ffi::ErrorKind::None, message: String::new() },
        Err(error) => ffi::Outcome { error: error_kind(error.kind()), message: error.to_string() },
    }
}

fn error_kind(kind: elea_library::ErrorKind) -> ffi::ErrorKind {
    match kind {
        elea_library::ErrorKind::Offline => ffi::ErrorKind::Offline,
        elea_library::ErrorKind::InvalidAddress => ffi::ErrorKind::InvalidAddress,
        elea_library::ErrorKind::Unauthorized | elea_library::ErrorKind::SignedOut => ffi::ErrorKind::Unauthorized,
        elea_library::ErrorKind::UnsupportedServer => ffi::ErrorKind::UnsupportedServer,
        elea_library::ErrorKind::ReadOnly => ffi::ErrorKind::ReadOnly,
        elea_library::ErrorKind::Keyring => ffi::ErrorKind::Keyring,
        // Told apart once the app has the Elea sign-in.
        elea_library::ErrorKind::InvalidCredentials
        | elea_library::ErrorKind::TooManyAttempts
        | elea_library::ErrorKind::Tls
        | elea_library::ErrorKind::AssetTrashed
        | elea_library::ErrorKind::NotContributor
        | elea_library::ErrorKind::Unsupported
        | elea_library::ErrorKind::Other => ffi::ErrorKind::Other,
    }
}

fn image(image: elea_library::Image) -> ffi::Image {
    ffi::Image { width: image.width, height: image.height, pixels: image.pixels }
}

fn empty_image() -> ffi::Image {
    ffi::Image { width: 0, height: 0, pixels: Vec::new() }
}
