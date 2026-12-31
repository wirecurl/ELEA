//! Bringing in the photos and videos of an import, and the `.xmp` files beside them, once its user started it.
//!
//! Every file goes through [`ingest_into`], so duplicates, pairs and contribution rules work as for an upload, and
//! what became of it is written in the same transaction. The run goes over what has no outcome yet, which makes it the
//! same whether it starts, goes on after a pause or was interrupted. A file waits for the one it belongs to; when
//! everything in an uploaded archive is through, the archive is removed.

use std::collections::HashMap;
use std::io::{self, Read};
use std::ops::ControlFlow;
use std::pin::Pin;
use std::task::{Context, Poll};

use elea_protocol::{ImportOptions, ImportReason, ImportState, LibraryKind, ResourceRole};
use rusqlite::Connection;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

use super::archive::{self, Failure};
use super::files::Files;
use super::fill::Bringing;
use super::matching::{self, Before};
use super::names::Part;
use super::{MAX_ORIGINAL, Stop};
use crate::db;
use crate::db::import_entries::{Ended, Entry, Known, Outcome};
use crate::error::Error;
use crate::ingest::{self, ClientFacts, Ingested, MAX_SIDECAR, Uploader, ingest_into};
use crate::jobs::Priority;
use crate::originals::reach::Visit;
use crate::state::AppState;
use crate::storage::{Sha256, StageError, StagedFile, Storage};

/// How many rows one transaction changes, and how many single files are read at a time.
const BATCH: u32 = 200;
/// The most files that are read for their metadata and placed at once.
const MAX_PLACING: usize = 4;

/// Brings in what is left of the import of `user`. Returns whether every file came through; those the server failed
/// at can be tried again.
pub async fn run(state: &AppState, import: Uuid, user: Uuid) -> Result<bool, Stop> {
    let (options, automatic) = state
        .store()
        .read(move |conn| {
            Ok::<_, Error>((db::imports::options(conn, import)?, db::imports::is_automatic(conn, import)?))
        })
        .await?;
    let files = Files::of(state, import).await?;
    let run = Run { state, import, user, options, automatic, files: &files };
    run.write(move |tx| Ok(db::import_entries::leave_out(tx, import, options)?)).await?;
    run.settle_known().await?;
    if !automatic {
        run.complete_earlier().await?;
    }
    let mut pending = run.pending().await?;
    loop {
        run.settle_copies().await?;
        run.remove_finished().await?;
        while run.bring_files().await? {
            run.settle_copies().await?;
            run.remove_finished().await?;
        }
        let archives =
            state.store().read(move |conn| Ok::<_, Error>(db::imports::archives_left(conn, import)?)).await?;
        for (archive, name) in archives {
            run.bring_archive(archive, name).await?;
            run.settle_copies().await?;
            run.remove_finished().await?;
        }
        let left = run.pending().await?;
        if left == 0 {
            break;
        }
        if left == pending {
            // Files that wait for each other, which only a contrived archive has, come in on their own.
            run.write(move |tx| Ok(db::import_entries::part_all(tx, import)?)).await?;
        }
        pending = left;
    }
    Ok(!state.store().read(move |conn| Ok::<_, Error>(db::import_entries::has_failed(conn, import)?)).await?)
}

#[derive(Clone, Copy)]
struct Run<'a> {
    state: &'a AppState,
    import: Uuid,
    user: Uuid,
    options: ImportOptions,
    automatic: bool,
    files: &'a Files,
}

/// A file read into staging, or why it could not be.
type Reading = (i64, Result<StagedFile, Unread>);

enum Unread {
    /// Its bytes are damaged.
    Broken,
    /// It was there when the import was looked through.
    Gone,
    Staging(StageError),
}

impl Run<'_> {
    async fn pending(&self) -> Result<u64, Stop> {
        let import = self.import;
        Ok(self.state.store().read(move |conn| Ok::<_, Error>(db::import_entries::pending(conn, import)?)).await?)
    }

    /// Changes something unless the user stopped the import.
    async fn write<T, F>(&self, change: F) -> Result<T, Stop>
    where
        F: FnOnce(&Connection) -> Result<T, Error> + Send + 'static,
        T: Send + 'static,
    {
        let import = self.import;
        self.state
            .change(
                move |tx| {
                    if db::imports::is(tx, import, ImportState::Running)? { change(tx).map(Some) } else { Ok(None) }
                },
            )
            .await?
            .ok_or(Stop::Asked)
    }

    /// Deals with the files whose bytes Elea knows, which need not be read again.
    async fn settle_known(&self) -> Result<(), Stop> {
        let (bringing, options) = (self.bringing(), self.options);
        let mut after = 0;
        loop {
            let last = self
                .write(move |tx| {
                    let leaders = db::import_entries::leaders(tx, bringing.import, after, BATCH)?;
                    for (id, sha256) in &leaders {
                        match db::import_entries::known(tx, bringing.user, sha256)? {
                            Some(Known::Present(asset)) => {
                                bringing.arrived(tx, &db::import_entries::entry(tx, *id)?, asset, Outcome::Present)?;
                            }
                            Some(Known::TakenBack(_)) if bringing.automatic => skip(tx, *id, ImportReason::InTrash)?,
                            Some(Known::TakenBack(asset)) => {
                                restore(tx, bringing.user, asset, options.library)?;
                                bringing.arrived(tx, &db::import_entries::entry(tx, *id)?, asset, Outcome::Created)?;
                            }
                            Some(Known::Trashed) => skip(tx, *id, ImportReason::InTrash)?,
                            Some(Known::Deleted) => skip(tx, *id, ImportReason::DeletedBefore)?,
                            None => {}
                        }
                    }
                    Ok(leaders.last().map(|(id, _)| *id))
                })
                .await?;
            match last {
                Some(last) => after = last,
                None => return Ok(()),
            }
        }
    }

    /// Gives the photos and videos that came in with other parts of the Takeout the descriptions and albums this one
    /// has for them.
    async fn complete_earlier(&self) -> Result<(), Stop> {
        let (bringing, import, user) = (self.bringing(), self.import, self.user);
        let (earlier, folders) = self
            .state
            .store()
            .read(move |conn| {
                let (earlier, _) = db::imports::earlier_parts(conn, import, user)?;
                let folders =
                    if earlier.is_empty() { Vec::new() } else { db::import_entries::folders(conn, import, &earlier)? };
                Ok::<_, Error>((earlier, folders))
            })
            .await?;
        for folder in folders.into_iter().filter(|folder| folder.media.earlier > 0) {
            if folder.sidecars.here > 0 {
                let (parts, directory) = (earlier.clone(), folder.directory.clone());
                let described = self
                    .state
                    .store()
                    .read(move |conn| Ok::<_, Error>(matching::described(conn, import, &parts, &directory)?))
                    .await?;
                for batch in described.chunks(BATCH as usize) {
                    let batch = batch.to_vec();
                    self.write(move |tx| {
                        for Before { asset, description } in batch {
                            if let Some(asset) = asset {
                                bringing.described(tx, asset, description)?;
                            }
                        }
                        Ok(())
                    })
                    .await?;
                }
            }
            if self.options.albums && folder.title.is_some() {
                let (parts, directory) = (earlier.clone(), folder.directory);
                let assets = self
                    .state
                    .store()
                    .read({
                        let directory = directory.clone();
                        move |conn| Ok::<_, Error>(db::import_entries::brought_by(conn, &parts, &directory)?)
                    })
                    .await?;
                for batch in assets.chunks(BATCH as usize) {
                    let (batch, directory) = (batch.to_vec(), directory.clone());
                    self.write(move |tx| {
                        batch.into_iter().try_for_each(|asset| bringing.joins_album(tx, &directory, asset))
                    })
                    .await?;
                }
            }
        }
        Ok(())
    }

    /// Gives the copies of a file the outcome of the one that stands for them, and puts it into their albums.
    async fn settle_copies(&self) -> Result<(), Stop> {
        let bringing = self.bringing();
        loop {
            let settled = self
                .write(move |tx| {
                    let copies = db::import_entries::settled_copies(tx, bringing.import, BATCH)?;
                    for copy in &copies {
                        match copy.asset {
                            Some(asset) => {
                                let entry = db::import_entries::entry(tx, copy.id)?;
                                bringing.arrived(tx, &entry, asset, Outcome::Present)?;
                            }
                            None => db::import_entries::copy_outcome(tx, copy.id)?,
                        }
                    }
                    Ok(copies.len())
                })
                .await?;
            if settled == 0 {
                return Ok(());
            }
        }
    }

    fn bringing(&self) -> Bringing {
        let ImportOptions { albums, archived, .. } = self.options;
        Bringing { import: self.import, user: self.user, albums, archived, automatic: self.automatic }
    }

    /// Brings in the next uploaded single files; returns whether there were any.
    async fn bring_files(&self) -> Result<bool, Stop> {
        let import = self.import;
        let files = self
            .state
            .store()
            .read(move |conn| Ok::<_, Error>(db::import_entries::ready_files(conn, import, BATCH)?))
            .await?;
        if files.is_empty() {
            return Ok(false);
        }
        let from = self.files.clone();
        self.bring(move |storage, read| {
            for file in files {
                let staged = match from.open(file.file, file.path) {
                    Ok(mut content) => stage(&storage, &mut content),
                    Err(_) if from.are_there() => Err(Unread::Gone),
                    Err(error) => return Err(error),
                };
                if read.blocking_send((file.entry, staged)).is_err() {
                    break;
                }
            }
            Ok(())
        })
        .await?;
        Ok(true)
    }

    async fn bring_archive(&self, file: Uuid, name: String) -> Result<(), Stop> {
        let ready: HashMap<i64, i64> = self
            .state
            .store()
            .read(move |conn| Ok::<_, Error>(db::import_entries::ready_in(conn, file)?))
            .await?
            .into_iter()
            .collect();
        if ready.is_empty() {
            return Ok(());
        }
        let from = self.files.clone();
        self.bring(move |storage, read| {
            let mut missing = ready.clone();
            let content = from.open(file, name.into_bytes())?;
            let walked = archive::walk(content, &|position| ready.contains_key(&position), &mut |head, content| {
                let Some(entry) = missing.remove(&head.position) else { return ControlFlow::Continue(()) };
                match read.blocking_send((entry, stage(&storage, content))) {
                    Ok(()) => ControlFlow::Continue(()),
                    Err(_) => ControlFlow::Break(()),
                }
            });
            if let Err(Failure::Unavailable(error)) = walked {
                return Err(error);
            }
            // The scan found them, so the archive broke since. Once nobody receives any more, they stay as they are.
            for entry in missing.into_values() {
                if read.blocking_send((entry, Err(Unread::Broken))).is_err() {
                    break;
                }
            }
            Ok(())
        })
        .await
    }

    /// Places what `read` sends, several files at once.
    async fn bring<R>(&self, read: R) -> Result<(), Stop>
    where
        R: FnOnce(Storage, mpsc::Sender<Reading>) -> io::Result<()> + Send + 'static,
    {
        let storage = self.state.storage().clone();
        let visit = storage.reach().visit().await?;
        let (sender, mut staged) = mpsc::channel(1);
        let reading = tokio::task::spawn_blocking(move || read(storage, sender));
        let at_once = self.state.media().limits().jobs.get().min(MAX_PLACING);
        let mut placing = JoinSet::new();
        let mut result = Ok(());
        while result.is_ok() {
            let Some((entry, file)) = staged.recv().await else { break };
            if placing.len() >= at_once {
                result = joined(placing.join_next().await);
            }
            if result.is_ok() {
                result = self.go_on().await;
            }
            if result.is_ok() {
                placing.spawn(place(self.state.clone(), self.bringing(), self.options, entry, file, visit));
            }
        }
        // What is being placed is finished, whatever else happened; the reading ends without a receiver.
        drop(staged);
        while let Some(placed) = placing.join_next().await {
            let placed = joined(Some(placed));
            result = result.and(placed);
        }
        let read = reading.await.map_err(Error::internal)?;
        result?;
        if read.is_err() {
            // The files of a cancelled import are gone.
            self.go_on().await?;
        }
        read.map_err(|error| self.files.unavailable(error))?;
        Ok(())
    }

    /// Ends the run once the user paused, cancelled or deleted the import.
    async fn go_on(&self) -> Result<(), Stop> {
        let import = self.import;
        let running = self
            .state
            .store()
            .read(move |conn| Ok::<_, Error>(db::imports::is(conn, import, ImportState::Running)?))
            .await?;
        if running { Ok(()) } else { Err(Stop::Asked) }
    }

    /// Removes the uploaded files with nothing left to bring in. A folder on the server stays as it is.
    async fn remove_finished(&self) -> Result<(), Stop> {
        if matches!(self.files, Files::OnServer(_)) {
            return Ok(());
        }
        let import = self.import;
        loop {
            let files = self
                .state
                .store()
                .read(move |conn| Ok::<_, Error>(db::imports::finished_files(conn, import, BATCH)?))
                .await?;
            if files.is_empty() {
                return Ok(());
            }
            for file in &files {
                let path = self.state.storage().import_path(import, *file);
                self.state.storage().discard(&path).await.map_err(Error::internal)?;
            }
            self.write(move |tx| Ok(db::imports::record_removed(tx, import, &files)?)).await?;
        }
    }
}

fn joined(placed: Option<Result<Result<(), Error>, tokio::task::JoinError>>) -> Result<(), Stop> {
    match placed {
        Some(Ok(placed)) => Ok(placed?),
        Some(Err(error)) => Err(Error::internal(error).into()),
        None => Ok(()),
    }
}

/// Copies `content` into staging. Blocks; only for threads that may.
fn stage(storage: &Storage, content: &mut dyn Read) -> Result<StagedFile, Unread> {
    let mut content = Blocking { inner: content, failed: false };
    match Handle::current().block_on(storage.stage(&mut content, MAX_ORIGINAL)) {
        Ok(staged) => Ok(staged),
        Err(_) if content.failed => Err(Unread::Broken),
        Err(error) => Err(Unread::Staging(error)),
    }
}

/// A blocking reader for [`Storage::stage`], which keeps apart whether reading or writing failed.
struct Blocking<'a> {
    inner: &'a mut dyn Read,
    failed: bool,
}

impl AsyncRead for Blocking<'_> {
    fn poll_read(mut self: Pin<&mut Self>, _: &mut Context<'_>, buffer: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let read = self.inner.read(buffer.initialize_unfilled());
        self.failed |= read.is_err();
        buffer.advance(read?);
        Poll::Ready(Ok(()))
    }
}

/// Where a file goes.
enum Plan {
    Place {
        role: ResourceRole,
        to: Option<Uuid>,
    },
    /// The asset has the file already.
    Present(Uuid),
    Skip(ImportReason),
    /// To be tried again with the photo it belongs to.
    Fail,
}

/// Places one file, read since `visit`, and writes what became of it. Only what keeps every other file from coming in as well is an error.
async fn place(
    state: AppState,
    bringing: Bringing,
    options: ImportOptions,
    entry: i64,
    staged: Result<StagedFile, Unread>,
    visit: Visit,
) -> Result<(), Error> {
    if matches!(staged, Err(Unread::Broken | Unread::Gone)) {
        // Of a share that went away nothing can be read either.
        state.storage().reach().still(visit).await?;
    }
    let staged = match staged {
        Ok(staged) => staged,
        Err(Unread::Broken) => return fail(&state, entry, ImportReason::Broken).await,
        Err(Unread::Gone) => return fail(&state, entry, ImportReason::Internal).await,
        Err(Unread::Staging(StageError::TooLarge { .. })) => return fail(&state, entry, ImportReason::TooLarge).await,
        Err(Unread::Staging(StageError::Full)) => return Err(Error::InsufficientStorage),
        Err(Unread::Staging(StageError::Io(error))) => return Err(Error::internal(error)),
    };
    let (sha256, size) = (staged.sha256(), staged.size());
    let (entry, plan) = state
        .store()
        .read(move |conn| {
            let entry = db::import_entries::entry(conn, entry)?;
            let plan = match entry.part_of {
                Some((Part::Xmp, _)) if size > MAX_SIDECAR => Plan::Skip(ImportReason::TooLarge),
                Some((Part::Xmp, photo)) => match db::import_entries::ended(conn, photo)? {
                    // It would change the photo.
                    Ended { asset: Some(asset), created: false, .. } if bringing.automatic => Plan::Present(asset),
                    _ => plan_xmp(conn, bringing.user, options.library, photo, sha256)?,
                },
                _ => plan(conn, bringing.user, &entry)?,
            };
            Ok::<_, Error>((entry, plan))
        })
        .await?;
    let (id, is_xmp) = (entry.id, matches!(entry.part_of, Some((Part::Xmp, _))));
    let (role, to) = match plan {
        Plan::Place { role, to } => (role, to),
        Plan::Present(asset) => {
            let ended = move |tx: &rusqlite::Transaction<'_>| {
                Ok(db::import_entries::end(tx, id, Outcome::Present, None, Some(asset))?)
            };
            return state.store().write(ended).await;
        }
        Plan::Fail => return fail(&state, id, ImportReason::Internal).await,
        Plan::Skip(reason) => {
            return state.store().write(move |tx| skip(tx, id, reason)).await;
        }
    };
    let facts = ClientFacts {
        role,
        original_filename: Some(entry.original_name().to_owned()),
        created_at: entry.created_at().and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok()),
        device_local_id: None,
        cloud_id: None,
        immich: None,
        camera_photo: None,
        library: options.library,
    };
    let uploader = Uploader { user: bringing.user, device: None };
    let record = move |conn: &Connection, placed: Ingested| {
        let outcome = match placed.outcome {
            ingest::Outcome::Created => Outcome::Created,
            ingest::Outcome::Extended => Outcome::Extended,
            ingest::Outcome::AlreadyPresent => Outcome::Present,
        };
        if is_xmp {
            bringing.told(conn, &entry, placed, outcome)
        } else {
            bringing.arrived(conn, &entry, placed.asset, outcome)
        }
    };
    match ingest_into(&state, staged, uploader, facts, to, Priority::Backlog, record).await {
        Ok(_) => Ok(()),
        Err(Error::Client { code: "unsupported_media", .. }) if is_xmp => {
            state.store().write(move |tx| skip(tx, id, ImportReason::Broken)).await
        }
        Err(Error::Client { code: "unsupported_media" | "role_mismatch", .. }) => {
            fail(&state, id, ImportReason::UnsupportedMedia).await
        }
        Err(Error::Internal(error)) => {
            tracing::error!(import = %bringing.import, entry = id, %error, "a file of an import could not be placed");
            fail(&state, id, ImportReason::Internal).await
        }
        Err(error) => Err(error),
    }
}

/// Decides whether a file is one of its own or joins the asset of the photo it belongs to.
fn plan(conn: &Connection, user: Uuid, entry: &Entry) -> Result<Plan, Error> {
    let alone = if entry.video { ResourceRole::Video } else { ResourceRole::Photo };
    let alone = Plan::Place { role: alone, to: None };
    let Some((part, of)) = entry.part_of else {
        return Ok(alone);
    };
    let of = db::import_entries::ended(conn, of)?;
    let Some(asset) = of.asset else {
        // The moving part of a photo that stays out does as well. Without the photo it is better than nothing.
        return Ok(match of.reason {
            Some(reason) if part == Part::Motion && of.skipped => Plan::Skip(reason),
            _ => alone,
        });
    };
    if db::assets::location(conn, user, asset)?.is_none_or(|location| location.trashed) {
        return Ok(Plan::Skip(ImportReason::InTrash));
    }
    match part {
        Part::Motion if db::assets::moves(conn, asset)? => Ok(Plan::Skip(ImportReason::MotionIncluded)),
        Part::Motion => Ok(Plan::Place { role: ResourceRole::PairedVideo, to: Some(asset) }),
        Part::Edited => {
            let role = if entry.video { ResourceRole::FullSizeVideo } else { ResourceRole::FullSizePhoto };
            // A photo that was in Elea before, or was edited there, keeps the look it has.
            let joins = db::import_entries::brought(conn, user, asset)?
                && !db::resources::has_role(conn, asset, role)?
                && db::edits::settings(conn, asset)?.is_none();
            Ok(if joins { Plan::Place { role, to: Some(asset) } } else { alone })
        }
        Part::Xmp => Ok(Plan::Skip(ImportReason::SidecarAlone)),
    }
}

/// Decides which asset an `.xmp` file with the hash `sha256` goes to: the one with the bytes of its `photo` in the
/// library the import is for. Of the same photo in another library it says nothing.
fn plan_xmp(
    conn: &Connection,
    user: Uuid,
    library: Option<LibraryKind>,
    photo: i64,
    sha256: Sha256,
) -> Result<Plan, Error> {
    let of = db::import_entries::ended(conn, photo)?;
    let Some(asset) = of.asset else {
        return Ok(match of.reason {
            Some(ImportReason::Internal) => Plan::Fail,
            Some(reason) if of.skipped => Plan::Skip(reason),
            _ => Plan::Skip(ImportReason::SidecarAlone),
        });
    };
    let target = match library {
        Some(kind) => library_of(conn, user, kind)?,
        None => db::assets::target_library_of(conn, user, asset)?,
    };
    let to = match db::import_entries::asset_in(conn, photo, target)? {
        Some((found, false)) => found,
        // Without a choice the photo counts as there wherever it is.
        _ if library.is_none() => asset,
        Some((_, true)) => return Ok(Plan::Skip(ImportReason::InTrash)),
        None => return Ok(Plan::Skip(ImportReason::SidecarElsewhere)),
    };
    if db::assets::location(conn, user, to)?.is_none_or(|location| location.trashed) {
        return Ok(Plan::Skip(ImportReason::InTrash));
    }
    let has = db::resources::has_blob(conn, to, sha256)?;
    Ok(if has { Plan::Present(to) } else { Plan::Place { role: ResourceRole::Sidecar, to: Some(to) } })
}

fn library_of(conn: &Connection, user: Uuid, kind: LibraryKind) -> Result<Uuid, Error> {
    match kind {
        LibraryKind::Personal => Ok(db::libraries::personal(conn, user)?),
        LibraryKind::Shared => db::libraries::shared_of_member(conn, user),
    }
}

/// Takes an asset that went with an earlier import out of the trash, and into the library it is to go to now.
fn restore(conn: &Connection, user: Uuid, asset: Uuid, library: Option<LibraryKind>) -> Result<(), Error> {
    let now = db::now();
    db::trash::restore(conn, user, &[asset], now)?;
    let Some(library) = library else {
        return Ok(());
    };
    let target = library_of(conn, user, library)?;
    if db::assets::location(conn, user, asset)?.is_some_and(|location| location.contributor == user) {
        db::assets::move_into(conn, &[asset], target, now)?;
    }
    Ok(())
}

fn skip(conn: &Connection, entry: i64, reason: ImportReason) -> Result<(), Error> {
    Ok(db::import_entries::end(conn, entry, Outcome::Skipped, Some(reason), None)?)
}

async fn fail(state: &AppState, entry: i64, reason: ImportReason) -> Result<(), Error> {
    state.store().write(move |tx| Ok(db::import_entries::end(tx, entry, Outcome::Failed, Some(reason), None)?)).await
}
