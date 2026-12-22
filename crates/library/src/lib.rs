//! The local photo library: a copy of an Immich account in SQLite, kept up to date in the
//! background, with the images the UI needs cached on disk.
//!
//! The UI reads only local data. Everything that needs the network runs on the library's own
//! threads and reports back through [`Event`]s.

mod account;
mod changes;
mod error;
mod export;
mod media;
mod model;
mod store;
mod sync;
mod video;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::Duration;

use elea_immich::{Access, ApiKey, BucketFilter, Client, MediaSize};
use tokio::sync::Notify;

pub use account::Secrets;
#[cfg(target_os = "linux")]
pub use account::SystemSecrets;
pub use elea_immich::AssetDetails;
pub use error::{Error, ErrorKind, Result};
pub use model::{
    Account, AlbumSummary, AssetRow, Image, ImageSize, MemoryKind, MemorySummary, PersonSummary, PlaceSummary, Queue,
    Scope, flags,
};

use account::AccountFile;
use changes::Change;
use media::{MediaCache, MediaKind};
use store::{Collection, Store};
use video::VideoServer;

/// Disk space for cached thumbnails and previews.
const MEDIA_CACHE_LIMIT: u64 = 4 << 30;

/// The longest wait before a change that could not be sent is tried again.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(300);

/// Where the library keeps its files.
#[derive(Debug, Clone)]
pub struct Paths {
    /// The store and the account settings.
    pub data: PathBuf,
    /// Cached images; may be deleted at any time.
    pub cache: PathBuf,
}

/// What the library tells the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The store changed; timelines and lists should be read again.
    Changed,
    RefreshStarted,
    RefreshFinished,
    /// Why the refresh failed, and the details for the curious.
    RefreshFailed(ErrorKind, String),
    /// Signed in, signed out, or the account settings changed.
    AccountChanged,
    /// Changes were queued or reached the server, or something holds them up; see [`Library::queue`].
    QueueChanged,
    /// The server rejected a change and the library undid it: why, and the details.
    ChangeFailed(ErrorKind, String),
}

/// Receives [`Event`]s on one of the library's threads.
pub type EventSink = Box<dyn Fn(Event) + Send + Sync>;

/// The library of the signed-in account. Cheap to clone; all clones share one store.
#[derive(Clone)]
pub struct Library {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library").field("paths", &self.inner.paths).finish_non_exhaustive()
    }
}

struct Inner {
    runtime: tokio::runtime::Runtime,
    store: Store,
    media: MediaCache,
    paths: Paths,
    secrets: Box<dyn Secrets>,
    events: EventSink,
    session: RwLock<Option<Session>>,
    refreshing: AtomicBool,
    video: tokio::sync::OnceCell<VideoServer>,
    /// Wakes the task that sends changes.
    wake: Arc<Notify>,
    /// Why the oldest change could not be sent yet.
    held_up: Mutex<Option<(ErrorKind, String)>>,
}

#[derive(Debug, Clone)]
struct Session {
    client: Client,
    file: AccountFile,
}

impl Library {
    /// Opens the store in `paths` and restores the saved account without touching the network.
    pub fn open(paths: Paths, secrets: Box<dyn Secrets>, events: EventSink) -> Result<Self> {
        std::fs::create_dir_all(&paths.data)?;
        std::fs::create_dir_all(&paths.cache)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("library")
            .enable_all()
            .build()?;
        let store = Store::open(&paths.data.join("library.sqlite3"))?;
        let media = MediaCache::open(paths.cache.join("media"), MEDIA_CACHE_LIMIT)?;

        let session = match AccountFile::load(&account_path(&paths))? {
            Some(file) => match secrets.load(&file.secret_name())? {
                Some(key) => Some(Session { client: connect(&file.server, &key, file.read_only)?, file }),
                None => None,
            },
            None => None,
        };
        let inner = Inner {
            runtime,
            store,
            media,
            paths,
            secrets,
            events,
            session: RwLock::new(session),
            refreshing: AtomicBool::new(false),
            video: tokio::sync::OnceCell::new(),
            wake: Arc::new(Notify::new()),
            held_up: Mutex::new(None),
        };
        let inner = Arc::new(inner);
        start_sending(&inner);
        Ok(Self { inner })
    }

    #[must_use]
    pub fn account(&self) -> Option<Account> {
        self.session().map(|session| session.file.account())
    }

    /// Checks the server and the key, then makes this the account of the library. Signing in to
    /// a different account replaces the local copy.
    pub fn sign_in(&self, server: &str, api_key: &str, read_only: bool) -> Result<Account> {
        let base = elea_immich::parse_server_address(server)?;
        let client = connect(base.as_str(), api_key, read_only)?;
        let (user, features) = self.inner.runtime.block_on(async {
            client.version().await?;
            tokio::try_join!(client.current_user(), client.features())
        })?;
        let file = AccountFile::new(base.to_string(), user, features, read_only);
        let previous = self.session();
        if previous.as_ref().is_some_and(|session| session.file.secret_name() != file.secret_name()) {
            self.inner.store.clear()?;
            self.inner.media.clear()?;
        }
        if let Some(previous) = previous.filter(|session| session.file.secret_name() != file.secret_name()) {
            self.inner.secrets.delete(&previous.file.secret_name())?;
        }
        self.inner.secrets.save(&file.secret_name(), api_key)?;
        file.save(&account_path(&self.inner.paths))?;
        let account = file.account();
        *self.inner.session.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Session { client, file });
        (self.inner.events)(Event::AccountChanged);
        (self.inner.events)(Event::QueueChanged);
        self.inner.wake.notify_one();
        self.refresh();
        Ok(account)
    }

    /// Forgets the account, its key and the local copy of its library, with the changes that have
    /// not reached the server.
    pub fn sign_out(&self) -> Result<()> {
        let previous = self.inner.session.write().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        if let Some(previous) = previous {
            self.inner.secrets.delete(&previous.file.secret_name())?;
        }
        AccountFile::remove(&account_path(&self.inner.paths))?;
        self.inner.store.clear()?;
        self.inner.media.clear()?;
        *lock(&self.inner.held_up) = None;
        (self.inner.events)(Event::AccountChanged);
        (self.inner.events)(Event::Changed);
        (self.inner.events)(Event::QueueChanged);
        Ok(())
    }

    /// Reads the library from the server in the background. Does nothing while a refresh runs or
    /// when no account is signed in.
    pub fn refresh(&self) {
        refresh(&self.inner);
    }

    /// Fetches which assets belong to an album or person in the background.
    pub fn refresh_members(&self, scope: &Scope) {
        let (filter, id) = match scope {
            Scope::Album(id) => (BucketFilter { album_id: Some(id.clone()), ..BucketFilter::default() }, id.clone()),
            Scope::Person(id) => (BucketFilter { person_id: Some(id.clone()), ..BucketFilter::default() }, id.clone()),
            _ => return,
        };
        let Some(session) = self.session() else { return };
        let inner = Arc::clone(&self.inner);
        let is_album = matches!(scope, Scope::Album(_));
        self.inner.runtime.spawn(async move {
            let result = match sync::asset_ids(&session.client, filter).await {
                Ok(ids) => {
                    let collection = if is_album { Collection::Album(&id) } else { Collection::Person(&id) };
                    inner.store.set_members(collection, &ids, jiff::Timestamp::now().as_second())
                }
                Err(error) => Err(error),
            };
            match result {
                Ok(()) => (inner.events)(Event::Changed),
                Err(error) => (inner.events)(Event::RefreshFailed(error.kind(), error.to_string())),
            }
        });
    }

    /// The assets of `scope` in display order.
    pub fn timeline(&self, scope: &Scope) -> Result<Vec<AssetRow>> {
        self.inner.store.timeline(scope, jiff::Timestamp::now().as_second())
    }

    pub fn albums(&self) -> Result<Vec<AlbumSummary>> {
        self.inner.store.albums()
    }

    pub fn people(&self) -> Result<Vec<PersonSummary>> {
        self.inner.store.people()
    }

    pub fn places(&self) -> Result<Vec<PlaceSummary>> {
        self.inner.store.places()
    }

    /// Memories due today or earlier.
    pub fn memories(&self) -> Result<Vec<MemorySummary>> {
        self.inner.store.memories(jiff::Timestamp::now().as_second())
    }

    /// The face of a person, from the cache or the server. Blocks; call it from a worker thread.
    pub fn face(&self, person_id: &str) -> Result<Image> {
        let bytes = if let Some(bytes) = self.inner.media.read(MediaKind::Face, person_id)? {
            bytes
        } else {
            let session = self.session().ok_or(Error::SignedOut)?;
            let bytes = self.inner.runtime.block_on(session.client.person_thumbnail(person_id))?;
            self.inner.media.write(MediaKind::Face, person_id, &bytes)?;
            bytes
        };
        media::decode(&bytes, None)
    }

    /// The profile picture of the signed-in user, from the cache or the server. Blocks; call it
    /// from a worker thread.
    pub fn picture(&self) -> Result<Image> {
        let session = self.session().ok_or(Error::SignedOut)?;
        if session.file.picture.is_none() {
            return Err(Error::NoPicture);
        }
        let user_id = &session.file.user_id;
        let bytes = if let Some(bytes) = self.inner.media.read(MediaKind::Picture, user_id)? {
            bytes
        } else {
            let bytes = self.inner.runtime.block_on(session.client.profile_picture(user_id))?;
            self.inner.media.write(MediaKind::Picture, user_id, &bytes)?;
            bytes
        };
        media::decode(&bytes, None)
    }

    pub fn asset_id(&self, key: i64) -> Result<String> {
        self.inner.store.asset_id(key)?.ok_or(Error::UnknownAsset)
    }

    /// The city where the asset was taken, if the server could name it.
    pub fn place(&self, key: i64) -> Result<Option<String>> {
        self.inner.store.place(key)
    }

    /// What the server knows about an asset beyond the timeline: camera, exposure, file and the
    /// people in it, with a description that has not reached the server yet. Blocks; call it from
    /// a worker thread.
    pub fn details(&self, key: i64) -> Result<AssetDetails> {
        let id = self.asset_id(key)?;
        let session = self.session().ok_or(Error::SignedOut)?;
        let mut details = self.inner.runtime.block_on(session.client.asset(&id))?;
        if let Some(description) = self.inner.store.pending_description(&id)? {
            details.description = Some(description).filter(|text| !text.trim().is_empty());
        }
        Ok(details)
    }

    /// Changes on their way to the server.
    pub fn queue(&self) -> Result<Queue> {
        Ok(Queue { pending: self.inner.store.pending_changes()?, held_up: lock(&self.inner.held_up).clone() })
    }

    pub fn set_favorite(&self, keys: &[i64], favorite: bool) -> Result<()> {
        self.change_assets(keys, |ids| Change::Favorite { ids, favorite })
    }

    /// Moves assets to the archive, or back to the timeline.
    pub fn set_archived(&self, keys: &[i64], archived: bool) -> Result<()> {
        self.change_assets(keys, |ids| Change::Archive { ids, archived })
    }

    pub fn trash(&self, keys: &[i64]) -> Result<()> {
        self.change_assets(keys, |ids| Change::Trash { ids })
    }

    pub fn restore(&self, keys: &[i64]) -> Result<()> {
        self.change_assets(keys, |ids| Change::Restore { ids })
    }

    /// Deletes assets for good. Only for an action the user confirmed.
    pub fn delete_permanently(&self, keys: &[i64]) -> Result<()> {
        self.change_assets(keys, |ids| Change::Delete { ids })
    }

    /// Deletes everything in the trash for good, as the library shows it now; what lands in the
    /// trash later stays. Only for an action the user confirmed.
    pub fn empty_trash(&self) -> Result<()> {
        self.enqueue(&Change::Delete { ids: self.inner.store.trashed_ids()? })
    }

    pub fn add_to_album(&self, album_id: &str, keys: &[i64]) -> Result<()> {
        self.change_assets(keys, |ids| Change::AddToAlbum { album: album_id.to_owned(), ids })
    }

    pub fn remove_from_album(&self, album_id: &str, keys: &[i64]) -> Result<()> {
        self.change_assets(keys, |ids| Change::RemoveFromAlbum { album: album_id.to_owned(), ids })
    }

    /// Gives an asset a description; an empty one removes it.
    pub fn set_description(&self, key: i64, description: &str) -> Result<()> {
        let id = self.asset_id(key)?;
        self.enqueue(&Change::Describe { id, description: description.to_owned() })
    }

    /// Assets that left the library since the keys were read are left out.
    fn change_assets(&self, keys: &[i64], change: impl FnOnce(Vec<String>) -> Change) -> Result<()> {
        self.enqueue(&change(self.inner.store.asset_ids(keys)?))
    }

    /// Applies a change to the store and queues it for the server. Refused for read-only accounts.
    fn enqueue(&self, change: &Change) -> Result<()> {
        let session = self.session().ok_or(Error::SignedOut)?;
        if session.file.read_only {
            return Err(elea_immich::Error::ReadOnly.into());
        }
        if change.is_empty() {
            return Ok(());
        }
        self.inner.store.enqueue(change)?;
        (self.inner.events)(Event::Changed);
        (self.inner.events)(Event::QueueChanged);
        self.inner.wake.notify_one();
        Ok(())
    }

    /// Saves the original file of an asset in `directory` under its original name, numbered when
    /// that name is taken, and returns where it went. Blocks; call it from a worker thread.
    pub fn export_original(&self, key: i64, directory: &Path) -> Result<PathBuf> {
        let id = self.asset_id(key)?;
        let session = self.session().ok_or(Error::SignedOut)?;
        self.inner.runtime.block_on(async {
            let details = session.client.asset(&id).await?;
            let (path, file) = export::create_unique(directory, &export::file_name(&details.file_name, &id))?;
            let written = async { export::write(session.client.original(&id).await?, file).await }.await;
            if written.is_err() {
                // No half-written file is left behind.
                let _ = std::fs::remove_file(&path);
            }
            written.map(|()| path)
        })
    }

    /// Asks the server for assets matching a description and keeps the answer for
    /// [`Scope::Search`]. `language` is the ISO 639-1 code of the query. Blocks; call it from a
    /// worker thread.
    pub fn search(&self, query: &str, language: &str) -> Result<()> {
        let session = self.session().ok_or(Error::SignedOut)?;
        let ids = self.inner.runtime.block_on(session.client.smart_search(query, language))?;
        self.inner.store.set_search_results(query, &ids, jiff::Timestamp::now().as_second())
    }

    /// Where a media player streams the video of an asset from. Valid while the library is open;
    /// call it outside the library's threads.
    pub fn video_url(&self, key: i64) -> Result<String> {
        let id = self.asset_id(key)?;
        self.stream_url(&id)
    }

    /// Where a media player streams the motion of a Live Photo from; `None` for other assets.
    /// Valid while the library is open; call it outside the library's threads.
    pub fn live_video_url(&self, key: i64) -> Result<Option<String>> {
        self.asset_id(key)?;
        self.inner.store.live_video_id(key)?.map(|id| self.stream_url(&id)).transpose()
    }

    fn stream_url(&self, id: &str) -> Result<String> {
        let inner: Weak<Inner> = Arc::downgrade(&self.inner);
        let clients: video::Clients = Arc::new(move || {
            let inner = inner.upgrade()?;
            let session = inner.session.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            session.as_ref().map(|session| session.client.clone())
        });
        let server = self.inner.runtime.block_on(self.inner.video.get_or_try_init(|| VideoServer::start(clients)))?;
        Ok(server.url(id))
    }

    /// A blurred stand-in drawn until the real image arrives.
    pub fn placeholder(&self, key: i64) -> Result<Option<Image>> {
        Ok(self.inner.store.thumbhash(key)?.as_deref().and_then(media::placeholder))
    }

    /// The image of an asset in the given size, from the cache or the server. Blocks; call it
    /// from a worker thread.
    pub fn image(&self, key: i64, size: ImageSize) -> Result<Image> {
        let id = self.asset_id(key)?;
        let (kind, server_size, bound) = match size {
            ImageSize::Small => (MediaKind::Thumbnail, MediaSize::Thumbnail, Some(64)),
            ImageSize::Regular => (MediaKind::Thumbnail, MediaSize::Thumbnail, None),
            ImageSize::Large => (MediaKind::Preview, MediaSize::Preview, Some(768)),
            ImageSize::Full => (MediaKind::Preview, MediaSize::Preview, None),
        };
        let bytes = if let Some(bytes) = self.inner.media.read(kind, &id)? {
            bytes
        } else {
            let session = self.session().ok_or(Error::SignedOut)?;
            let bytes = self.inner.runtime.block_on(session.client.media(&id, server_size))?;
            self.inner.media.write(kind, &id, &bytes)?;
            bytes
        };
        media::decode(&bytes, bound)
    }

    fn session(&self) -> Option<Session> {
        self.inner.session()
    }
}

impl Inner {
    fn session(&self) -> Option<Session> {
        self.session.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

/// Reads the library from the server in the background, unless a refresh runs already or nobody is
/// signed in.
fn refresh(inner: &Arc<Inner>) {
    let Some(session) = inner.session() else { return };
    if inner.refreshing.swap(true, Ordering::AcqRel) {
        return;
    }
    let task = Arc::clone(inner);
    inner.runtime.spawn(async move {
        let inner = task;
        (inner.events)(Event::RefreshStarted);
        let result = async {
            let (user, features) = tokio::try_join!(session.client.current_user(), session.client.features())?;
            update_account(&inner, &session.file.secret_name(), user, features)?;
            let epoch = inner.store.begin_refresh();
            inner.store.apply(&sync::snapshot(&session.client).await?, epoch)
        }
        .await;
        inner.refreshing.store(false, Ordering::Release);
        match result {
            Ok(()) => {
                (inner.events)(Event::Changed);
                (inner.events)(Event::RefreshFinished);
                // The server answers again; changes that waited for it need not wait any longer.
                inner.wake.notify_one();
            }
            Err(error) => (inner.events)(Event::RefreshFailed(error.kind(), error.to_string())),
        }
    });
}

/// Sends queued changes in order, one at a time, for as long as the library is open. A change the
/// server cannot take now is tried again later and holds up the ones after it; a change it rejects
/// is undone.
fn start_sending(inner: &Arc<Inner>) {
    let library = Arc::downgrade(inner);
    let wake = Arc::clone(&inner.wake);
    inner.runtime.spawn(async move {
        let mut sending = Sending::default();
        loop {
            // Holds the library only while it works, so closing it ends this task.
            let next = match library.upgrade() {
                Some(inner) => send_next(&inner, &mut sending).await,
                None => return,
            };
            match next {
                Next::Now => {}
                Next::Later(delay) => {
                    tokio::select! {
                        () = tokio::time::sleep(delay) => {}
                        () = wake.notified() => {}
                    }
                }
                Next::Idle => wake.notified().await,
            }
        }
    });
}

#[derive(Debug, Default)]
struct Sending {
    /// Attempts in a row that did not get through.
    failures: u32,
    /// Whether a change got through since the queue was last empty.
    sent: bool,
}

enum Next {
    Now,
    Later(Duration),
    /// Until something is queued or the account changes.
    Idle,
}

impl Sending {
    fn wait(&mut self, inner: &Inner, error: &Error) -> Next {
        self.failures = self.failures.saturating_add(1);
        hold_up(inner, Some((error.kind(), error.to_string())));
        Next::Later(MAX_RETRY_DELAY.min(Duration::from_secs(1 << self.failures.min(9))))
    }
}

async fn send_next(inner: &Arc<Inner>, sending: &mut Sending) -> Next {
    let (session, (id, change)) = match (inner.session(), inner.store.next_change()) {
        (_, Err(error)) => return sending.wait(inner, &error),
        (Some(session), Ok(Some(next))) => (session, next),
        _ => {
            // A refresh confirms what arrived and drops the sent changes from the queue.
            if std::mem::take(&mut sending.sent) {
                refresh(inner);
            }
            // Signed out while a change was held up, it no longer is.
            sending.failures = 0;
            hold_up(inner, None);
            return Next::Idle;
        }
    };
    match change.send(&session.client).await {
        Ok(()) => {
            if let Err(error) = inner.store.complete(id) {
                return sending.wait(inner, &error);
            }
        }
        // Nothing wrong with the change itself: it waits for the server or for a usable key.
        Err(error @ (elea_immich::Error::Unauthorized | elea_immich::Error::ReadOnly)) => {
            return sending.wait(inner, &error.into());
        }
        Err(error) if error.is_transient() => return sending.wait(inner, &error.into()),
        Err(error) => {
            if let Err(error) = inner.store.reject(id) {
                return sending.wait(inner, &error);
            }
            let error = Error::from(error);
            (inner.events)(Event::Changed);
            (inner.events)(Event::ChangeFailed(error.kind(), error.to_string()));
        }
    }
    sending.failures = 0;
    sending.sent = true;
    hold_up(inner, None);
    (inner.events)(Event::QueueChanged);
    Next::Now
}

fn hold_up(inner: &Inner, reason: Option<(ErrorKind, String)>) {
    let mut held_up = lock(&inner.held_up);
    if *held_up != reason {
        *held_up = reason;
        drop(held_up);
        (inner.events)(Event::QueueChanged);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Keeps the account in step with the user's name, email and picture on the server.
fn update_account(
    inner: &Inner,
    account: &str,
    user: elea_immich::User,
    features: elea_immich::ServerFeatures,
) -> Result<()> {
    let mut session = inner.session.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    // Signed out or into another account while the user was fetched.
    let Some(current) = session.as_mut().filter(|current| current.file.secret_name() == account) else {
        return Ok(());
    };
    let mut file = current.file.clone();
    if !file.update(user, features) {
        return Ok(());
    }
    if file.picture != current.file.picture {
        inner.media.remove(MediaKind::Picture, &file.user_id)?;
    }
    file.save(&account_path(&inner.paths))?;
    current.file = file;
    drop(session);
    (inner.events)(Event::AccountChanged);
    Ok(())
}

fn account_path(paths: &Paths) -> PathBuf {
    paths.data.join("account.json")
}

fn connect(server: &str, key: &str, read_only: bool) -> Result<Client> {
    let base = elea_immich::parse_server_address(server)?;
    let access = if read_only { Access::ReadOnly } else { Access::ReadWrite };
    Ok(Client::new(base, ApiKey::new(key)?, access)?)
}
