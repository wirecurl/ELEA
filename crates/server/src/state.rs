//! The state shared by every request handler and background job.

use std::sync::Arc;

use elea_media::Media;
use rusqlite::Transaction;
use tokio::sync::{Mutex, MutexGuard, Notify, watch};

use crate::api::Streams;
use crate::auth::app_sign_in::AppSignIns;
use crate::auth::confirmation::Confirmations;
use crate::auth::passkey::Passkeys;
use crate::auth::password::Passwords;
use crate::auth::throttle::Throttle;
use crate::codes::CodeReader;
use crate::config::Config;
use crate::copies::Copies;
use crate::db;
use crate::db::album_counts::Counts;
use crate::db::collections;
use crate::db::trips;
use crate::derived::{Derived, Probes};
use crate::downloads::Downloads;
use crate::error::Error;
use crate::export::parts::Exports;
use crate::faces::Faces;
use crate::guest_work::GuestWork;
use crate::guests::Guests;
use crate::imports::Turn;
use crate::oidc::Oidc;
use crate::restore::Restores;
use crate::search::Search;
use crate::secrets::Secrets;
#[cfg(test)]
use crate::space::Room;
use crate::space::Space;
use crate::storage::Storage;
use crate::store::Store;
use crate::subjects::Subjects;
use crate::text::TextReader;
use crate::tiles::Tiles;
use crate::uploads::Slots;
use crate::usage::Usage;

/// Everything a handler needs, cheap to clone.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    version: &'static str,
    config: Config,
    store: Store,
    storage: Storage,
    space: Space,
    usage: Usage,
    derived: Derived,
    media: Media,
    strangers_media: Media,
    guests: Guests,
    guest_work: GuestWork,
    passwords: Passwords,
    search: Search,
    faces: Faces,
    texts: TextReader,
    subjects: Subjects,
    codes: CodeReader,
    passkeys: Passkeys,
    confirmations: Confirmations,
    app_sign_ins: AppSignIns,
    secrets: Secrets,
    throttle: Throttle,
    oidc: Oidc,
    uploads: Slots,
    downloads: Downloads,
    copies: Copies,
    exports: Exports,
    tiles: Tiles,
    album_counts: Counts,
    collections: collections::Lists,
    trips: trips::Lists,
    probes: Probes,
    imports: Turn,
    jobs_queued: Notify,
    schedules_changed: Notify,
    changes: watch::Sender<i64>,
    sign_outs: watch::Sender<u64>,
    streams: Streams,
    stopping: watch::Sender<bool>,
    snapshot: Mutex<()>,
    restores: Restores,
}

impl AppState {
    /// `version` is the server's version as reported to clients.
    #[must_use]
    #[expect(clippy::too_many_arguments, reason = "each is a part of the server opened by the caller")]
    pub fn new(
        version: &'static str,
        config: Config,
        store: Store,
        storage: Storage,
        derived: Derived,
        media: Media,
        passwords: Passwords,
        search: Search,
        faces: Faces,
        texts: TextReader,
        subjects: Subjects,
        codes: CodeReader,
    ) -> Self {
        let secrets = Secrets::new(config.secret_key_file.clone());
        let passkeys = Passkeys::new(config.public_url.as_ref());
        let space = Space::of(&config, &storage);
        let tiles = Tiles::new(derived.map_tiles_dir(), space.clone());
        Self {
            inner: Arc::new(Inner {
                version,
                config,
                store,
                storage: storage.watched_by(space.clone()),
                space,
                usage: Usage::default(),
                derived,
                strangers_media: media.for_strangers(),
                guests: Guests::default(),
                guest_work: GuestWork::default(),
                media,
                passwords,
                search,
                faces,
                texts,
                subjects,
                codes,
                passkeys,
                confirmations: Confirmations::default(),
                app_sign_ins: AppSignIns::default(),
                secrets,
                throttle: Throttle::default(),
                oidc: Oidc::default(),
                uploads: Slots::default(),
                downloads: Downloads::default(),
                copies: Copies::default(),
                exports: Exports::default(),
                tiles,
                album_counts: Counts::default(),
                collections: collections::Lists::default(),
                trips: trips::Lists::default(),
                probes: Probes::default(),
                imports: Turn::default(),
                jobs_queued: Notify::new(),
                schedules_changed: Notify::new(),
                changes: watch::Sender::new(0),
                sign_outs: watch::Sender::new(0),
                streams: Streams::default(),
                stopping: watch::Sender::new(false),
                snapshot: Mutex::new(()),
                restores: Restores::default(),
            }),
        }
    }

    /// The highest sequence number committed since the server started, 0 before the first change. It moves whenever
    /// a row that clients mirror changes.
    #[must_use]
    pub fn changes(&self) -> watch::Receiver<i64> {
        self.inner.changes.subscribe()
    }

    /// Moves whenever a web session ends, a device is revoked or a user is disabled, so event streams check whether
    /// they may go on.
    pub(crate) fn sign_outs(&self) -> watch::Receiver<u64> {
        self.inner.sign_outs.subscribe()
    }

    /// Tells event streams that sessions or devices ended, once that is committed.
    pub(crate) fn signed_out(&self) {
        self.inner.sign_outs.send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Asks the job runner and open event streams to finish, as when the server shuts down.
    pub fn stop(&self) {
        self.inner.stopping.send_replace(true);
    }

    /// Completes once [`AppState::stop`] was called.
    pub async fn stopped(&self) {
        let mut stopping = self.inner.stopping.subscribe();
        // The sender lives as long as `self`, so waiting cannot fail.
        let _ = stopping.wait_for(|stopping| *stopping).await;
    }

    /// Whether [`AppState::stop`] was called.
    pub(crate) fn is_stopping(&self) -> bool {
        *self.inner.stopping.borrow()
    }

    pub(crate) fn version(&self) -> &'static str {
        self.inner.version
    }

    pub(crate) fn config(&self) -> &Config {
        &self.inner.config
    }

    pub(crate) fn store(&self) -> &Store {
        &self.inner.store
    }

    pub(crate) fn storage(&self) -> &Storage {
        &self.inner.storage
    }

    /// The free space on the server's disks.
    pub(crate) fn space(&self) -> &Space {
        &self.inner.space
    }

    /// What the server's files take up, as last measured.
    pub(crate) fn usage(&self) -> &Usage {
        &self.inner.usage
    }

    pub(crate) fn derived(&self) -> &Derived {
        &self.inner.derived
    }

    pub(crate) fn media(&self) -> &Media {
        &self.inner.media
    }

    /// The media tools for files that guests send.
    pub(crate) fn strangers_media(&self) -> &Media {
        &self.inner.strangers_media
    }

    pub(crate) fn guests(&self) -> &Guests {
        &self.inner.guests
    }

    pub(crate) fn guest_work(&self) -> &GuestWork {
        &self.inner.guest_work
    }

    pub(crate) fn passwords(&self) -> &Passwords {
        &self.inner.passwords
    }

    pub(crate) fn search(&self) -> &Search {
        &self.inner.search
    }

    pub(crate) fn faces(&self) -> &Faces {
        &self.inner.faces
    }

    pub(crate) fn texts(&self) -> &TextReader {
        &self.inner.texts
    }

    pub(crate) fn subjects(&self) -> &Subjects {
        &self.inner.subjects
    }

    /// What reads QR codes.
    pub(crate) fn codes(&self) -> &CodeReader {
        &self.inner.codes
    }

    pub(crate) fn passkeys(&self) -> &Passkeys {
        &self.inner.passkeys
    }

    /// The sessions and devices whose users proved themselves again lately.
    pub(crate) fn confirmations(&self) -> &Confirmations {
        &self.inner.confirmations
    }

    /// Sign-ins of apps through the browser in progress.
    pub(crate) fn app_sign_ins(&self) -> &AppSignIns {
        &self.inner.app_sign_ins
    }

    pub(crate) fn secrets(&self) -> &Secrets {
        &self.inner.secrets
    }

    pub(crate) fn throttle(&self) -> &Throttle {
        &self.inner.throttle
    }

    /// Sign-ins at OIDC providers in progress, and what is known about the providers.
    pub(crate) fn oidc(&self) -> &Oidc {
        &self.inner.oidc
    }

    /// Who is working on which resumable upload.
    pub(crate) fn uploads(&self) -> &Slots {
        &self.inner.uploads
    }

    pub(crate) fn downloads(&self) -> &Downloads {
        &self.inner.downloads
    }

    /// The copies being made for users to pass on.
    pub(crate) fn copies(&self) -> &Copies {
        &self.inner.copies
    }

    /// What the albums show as last counted.
    pub(crate) fn album_counts(&self) -> &Counts {
        &self.inner.album_counts
    }

    pub(crate) fn collections(&self) -> &collections::Lists {
        &self.inner.collections
    }

    pub(crate) fn trips(&self) -> &trips::Lists {
        &self.inner.trips
    }

    /// The map's tiles, cached in the derived directory.
    pub(crate) fn tiles(&self) -> &Tiles {
        &self.inner.tiles
    }

    /// The same state with its map tiles fetched from `upstream` instead, cached up to `cap` bytes.
    #[cfg(test)]
    pub(crate) fn with_tile_server(self, upstream: String, cap: u64) -> Self {
        let Ok(mut inner) = std::sync::Arc::try_unwrap(self.inner) else { panic!("the state is still shared") };
        inner.tiles = Tiles::with(inner.derived.map_tiles_dir(), inner.space.clone(), upstream, cap);
        Self { inner: std::sync::Arc::new(inner) }
    }

    /// The same state with other media tools.
    #[cfg(test)]
    pub(crate) fn with_media(self, media: Media) -> Self {
        let Ok(mut inner) = std::sync::Arc::try_unwrap(self.inner) else { panic!("the state is still shared") };
        inner.strangers_media = media.for_strangers();
        inner.media = media;
        Self { inner: std::sync::Arc::new(inner) }
    }

    /// The same state with another reader of QR codes.
    #[cfg(test)]
    pub(crate) fn with_codes(self, codes: CodeReader) -> Self {
        let Ok(mut inner) = std::sync::Arc::try_unwrap(self.inner) else { panic!("the state is still shared") };
        inner.codes = codes;
        Self { inner: std::sync::Arc::new(inner) }
    }

    /// The same state on disks of which `room` tells how full they are.
    #[cfg(test)]
    pub(crate) fn with_room(
        self,
        room: impl Fn(&std::path::Path) -> std::io::Result<Room> + Send + Sync + 'static,
    ) -> Self {
        let Ok(mut inner) = std::sync::Arc::try_unwrap(self.inner) else { panic!("the state is still shared") };
        let space = Space::of_probed(&inner.config, &inner.storage, room);
        inner.storage = inner.storage.watched_by(space.clone());
        inner.tiles = Tiles::new(inner.derived.map_tiles_dir(), space.clone());
        inner.space = space;
        Self { inner: std::sync::Arc::new(inner) }
    }

    pub(crate) fn probes(&self) -> &Probes {
        &self.inner.probes
    }

    /// Which import is at work.
    pub(crate) fn imports(&self) -> &Turn {
        &self.inner.imports
    }

    pub(crate) fn streams(&self) -> &Streams {
        &self.inner.streams
    }

    /// Held while a snapshot of the database is written, so only one is written at a time.
    pub(crate) async fn snapshot_lock(&self) -> MutexGuard<'_, ()> {
        self.inner.snapshot.lock().await
    }

    /// The restore of a snapshot that runs, or ran last.
    pub(crate) fn restores(&self) -> &Restores {
        &self.inner.restores
    }

    /// The exports users are preparing.
    pub(crate) fn exports(&self) -> &Exports {
        &self.inner.exports
    }

    /// Wakes the job runner after jobs were queued.
    pub(crate) fn jobs_queued(&self) {
        self.inner.jobs_queued.notify_one();
    }

    pub(crate) async fn wait_for_jobs(&self) {
        self.inner.jobs_queued.notified().await;
    }

    /// Has the scheduler look at its times again after one was changed.
    pub(crate) fn schedules_changed(&self) {
        self.inner.schedules_changed.notify_one();
    }

    pub(crate) async fn wait_for_schedules(&self) {
        self.inner.schedules_changed.notified().await;
    }

    /// Runs `f` in a write transaction and, once it is committed, tells subscribers of [`AppState::changes`] about
    /// the sequence numbers it used.
    pub(crate) async fn change<T, F>(&self, f: F) -> Result<T, Error>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T, Error> + Send + 'static,
        T: Send + 'static,
    {
        let (value, seq) = self
            .store()
            .write(move |tx| {
                let value = f(tx)?;
                Ok::<_, Error>((value, db::current_seq(tx)?))
            })
            .await?;
        self.inner.changes.send_if_modified(|latest| {
            let moved = seq > *latest;
            *latest = (*latest).max(seq);
            moved
        });
        Ok(value)
    }
}
