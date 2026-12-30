//! Restoring on a running server, one at a time, with how far it is for the web app to show.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use elea_protocol::{Restore, RestoreState, SnapshotChanges, SnapshotContents};
use rusqlite::{Connection, TransactionBehavior};
use time::OffsetDateTime;

use super::back::{self, Input};
use super::{Copy, RestoreError, blocking, check_originals, check_secret_key, is_unused, open_read_only};
use crate::auth::token::TokenHash;
use crate::db;
use crate::error::Error;
use crate::originals::identity::LibraryId;
use crate::snapshots::{self, Snapshot};
use crate::state::AppState;
use crate::store;

/// The restore that runs, or ran last.
#[derive(Debug, Clone, Default)]
pub struct Restores(Arc<Mutex<Inner>>);

#[derive(Debug)]
struct Inner {
    last: Restore,
    /// The invitation a fresh server's restore was started with. The restored database does not know it.
    invitation: Option<TokenHash>,
    /// What the snapshots hold, by name and size. A snapshot never changes.
    contents: HashMap<(String, u64), Option<SnapshotContents>>,
}

impl Default for Inner {
    fn default() -> Self {
        Self { last: fresh(RestoreState::Idle, None), invitation: None, contents: HashMap::new() }
    }
}

fn fresh(state: RestoreState, snapshot: Option<String>) -> Restore {
    Restore {
        state,
        snapshot,
        checked: 0,
        to_check: 0,
        saved_as: None,
        changes: None,
        missing: 0,
        secrets_sealed: false,
        error: None,
        finished_at: None,
    }
}

impl Restores {
    pub(crate) fn last(&self) -> Restore {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).last.clone()
    }

    /// Whether the restore that runs, or ran last, was started with this invitation.
    pub(crate) fn is_of(&self, invitation: TokenHash) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).invitation == Some(invitation)
    }

    /// Takes the place of the one restore that may run.
    fn begin(&self, snapshot: &str, invitation: Option<TokenHash>) -> Result<(), Error> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(inner.last.state, RestoreState::Idle | RestoreState::Done | RestoreState::Failed) {
            return Err(Error::conflict("restore_running", "a snapshot is being restored already"));
        }
        inner.last = fresh(RestoreState::Reading, Some(snapshot.to_owned()));
        inner.invitation = invitation;
        Ok(())
    }

    fn update(&self, change: impl FnOnce(&mut Restore)) {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner).last);
    }

    fn enter(&self, state: RestoreState) {
        self.update(|restore| restore.state = state);
    }

    fn finish(&self, result: Result<(), RestoreError>) {
        self.update(|restore| {
            restore.finished_at = Some(OffsetDateTime::now_utc());
            match result {
                Ok(()) => restore.state = RestoreState::Done,
                Err(error) => {
                    tracing::error!(%error, snapshot = restore.snapshot, "a snapshot was not restored");
                    restore.state = RestoreState::Failed;
                    restore.error = Some(error.code().to_owned());
                    if let RestoreError::Incomplete(damaged) = &error {
                        restore.missing = count(damaged.len());
                    }
                }
            }
        });
    }
}

fn count(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

/// The snapshots of the server, newest first, with what each holds.
pub(crate) async fn list(state: &AppState) -> Result<Vec<(Snapshot, Option<SnapshotContents>)>, Error> {
    let (dir, restores) = (snapshots::dir(&state.config().data_dir), state.restores().clone());
    tokio::task::spawn_blocking(move || {
        let snapshots = snapshots::list(&dir)?;
        let mut known = std::mem::take(&mut restores.0.lock().unwrap_or_else(PoisonError::into_inner).contents);
        let mut listed = Vec::with_capacity(snapshots.len());
        let mut contents = HashMap::with_capacity(snapshots.len());
        for snapshot in snapshots {
            let key = (snapshot.name.clone(), snapshot.size);
            let held = known.remove(&key).unwrap_or_else(|| {
                read_contents(&dir.join(&snapshot.name))
                    .inspect_err(|error| tracing::warn!(name = snapshot.name, %error, "cannot read a snapshot"))
                    .ok()
            });
            contents.insert(key, held);
            listed.push((snapshot, held));
        }
        restores.0.lock().unwrap_or_else(PoisonError::into_inner).contents = contents;
        Ok(listed)
    })
    .await
    .map_err(Error::internal)?
    .map_err(|error: std::io::Error| Error::internal(error))
}

fn read_contents(path: &std::path::Path) -> Result<SnapshotContents, RestoreError> {
    let conn = open_read_only(path)?;
    let (found, latest) = (store::schema_version(&conn)?, store::latest_version());
    if found > latest {
        return Err(RestoreError::TooNew { found, latest });
    }
    Ok(conn.query_row(
        "SELECT (SELECT count(*) FROM assets WHERE trashed_at IS NULL AND primary_resource_id IS NOT NULL), \
           (SELECT count(*) FROM albums), (SELECT count(*) FROM users)",
        [],
        |row| {
            Ok(SnapshotContents {
                photos: db::unsigned(0, row.get(0)?)?,
                albums: db::unsigned(1, row.get(1)?)?,
                users: db::unsigned(2, row.get(2)?)?,
            })
        },
    )?)
}

async fn find(state: &AppState, name: &str) -> Result<(Snapshot, PathBuf), Error> {
    let (dir, name) = (snapshots::dir(&state.config().data_dir), name.to_owned());
    tokio::task::spawn_blocking(move || snapshots::find(&dir, &name))
        .await
        .map_err(Error::internal)?
        .map_err(Error::internal)?
        .ok_or_else(|| Error::not_found("snapshot_not_found"))
}

fn refused(error: RestoreError) -> Error {
    match error.code() {
        "internal" => Error::internal(error),
        "insufficient_storage" => Error::InsufficientStorage,
        "originals_unavailable" => Error::OriginalsAway,
        code => Error::client(axum::http::StatusCode::CONFLICT, code, error.to_string()),
    }
}

/// What going back to the snapshot called `name` would change now.
pub(crate) async fn compare(state: &AppState, name: &str) -> Result<SnapshotChanges, Error> {
    let (snapshot, path) = find(state, name).await?;
    let (store, storage, space) = (state.store().clone(), state.storage().clone(), state.space().clone());
    let data_dir = state.config().data_dir.clone();
    let compared = blocking(move || {
        if !space.fits_restore(snapshot.size) {
            return Err(RestoreError::Full);
        }
        let copy = Copy::of(&path, &data_dir)?;
        let mut conn = store.reader()?;
        back::beside(&mut conn, &copy.path, |conn| {
            // One read transaction, so every count is about the same moment.
            let tx = conn.transaction()?;
            let mut damaged = HashSet::new();
            for (sha256, size) in back::dropped_since(&tx)? {
                if !storage.holds(sha256, size)? {
                    damaged.insert(sha256);
                }
            }
            back::plan(&tx, &Input { made_at: snapshot.created_at, damaged, now: db::now() })
        })
    });
    state.storage().reach().judging(compared).await.map_err(refused)
}

/// Starts going back to the snapshot called `name`, and gives everybody's photos that arrived since an album called
/// `album_name`. Fails at once when there is no such snapshot or another is being restored.
pub(crate) async fn go_back(state: &AppState, name: &str, album_name: String) -> Result<Restore, Error> {
    let (snapshot, path) = find(state, name).await?;
    state.restores().begin(name, None)?;
    let running = state.clone();
    tokio::spawn(async move {
        let result = run_back(&running, snapshot, path, album_name).await;
        running.restores().finish(result);
    });
    Ok(state.restores().last())
}

async fn run_back(state: &AppState, snapshot: Snapshot, path: PathBuf, album_name: String) -> Result<(), RestoreError> {
    let restores = state.restores();
    let (store, storage, space) = (state.store().clone(), state.storage().clone(), state.space().clone());
    let data_dir = state.config().data_dir.clone();
    let size = snapshot.size;
    let copy = blocking(move || {
        if !space.fits_restore(size) {
            return Err(RestoreError::Full);
        }
        Copy::of(&path, &data_dir)
    })
    .await?;

    restores.enter(RestoreState::Checking);
    // What is found whole stays until the snapshot is back.
    let _kept = state.storage().keep_all().await;
    let asking = Arc::new(());
    let (reading, checking) = (state.clone(), Checking::of(state, &asking));
    let check = blocking(move || {
        // Nobody reads what no asset refers to any more, so only these may have been damaged without a trace.
        let dropped = back::beside(&mut reading.store().reader()?, &copy.path, |conn| Ok(back::dropped_since(conn)?))?;
        let blobs: Vec<_> = dropped.into_iter().map(|(sha256, size)| super::Blob { sha256, size }).collect();
        let damaged = check_originals(&storage, &blobs, &mut |at| checking.report(at))?;
        Ok((copy, damaged.into_iter().map(|damaged| damaged.sha256).collect::<HashSet<_>>()))
    });
    let (copy, damaged) = state.storage().reach().judging(check).await?;

    restores.enter(RestoreState::Saving);
    let saved = snapshots::make_before_restore(state, snapshot.name.clone()).await.map_err(back_internal)?;
    restores.update(|restore| restore.saved_as = Some(saved.name));

    restores.enter(RestoreState::Switching);
    let changes = blocking(move || {
        store.exclusively(|conn| {
            let changes = back::beside(conn, &copy.path, |conn| {
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let input = Input { made_at: snapshot.created_at, damaged, now: db::now() };
                let changes = back::go(&tx, &input, &album_name)?;
                tx.commit()?;
                Ok(changes)
            })?;
            shrink_journal(conn);
            Ok(changes)
        })
    })
    .await?;
    tracing::info!(
        snapshot = snapshot.name,
        photos_back = changes.photos_back,
        photos_since = changes.photos_since,
        photos_lost = changes.photos_lost,
        "went back to a snapshot"
    );
    restores.update(|restore| restore.changes = Some(changes));
    announce(state).await;
    Ok(())
}

fn back_internal(error: Error) -> RestoreError {
    match error {
        Error::InsufficientStorage => RestoreError::Full,
        Error::OriginalsAway => RestoreError::Away,
        error => RestoreError::Other(error.into()),
    }
}

/// Starts restoring the snapshot called `name` on a server without accounts, for whoever holds `invitation`.
pub(crate) async fn restore_backup(
    state: &AppState,
    name: &str,
    without_missing: bool,
    invitation: TokenHash,
) -> Result<Restore, Error> {
    let (snapshot, path) = find(state, name).await?;
    state.restores().begin(name, Some(invitation))?;
    let running = state.clone();
    tokio::spawn(async move {
        let result = run_backup(&running, snapshot, path, without_missing).await;
        running.restores().finish(result);
    });
    Ok(state.restores().last())
}

async fn run_backup(
    state: &AppState,
    snapshot: Snapshot,
    path: PathBuf,
    without_missing: bool,
) -> Result<(), RestoreError> {
    let restores = state.restores();
    let (space, data_dir) = (state.space().clone(), state.config().data_dir.clone());
    let copy = blocking(move || {
        if !space.fits_restore(snapshot.size) {
            return Err(RestoreError::Full);
        }
        Copy::of(&path, &data_dir)
    })
    .await?;

    restores.enter(RestoreState::Checking);
    let asking = Arc::new(());
    let (checking, storage) = (Checking::of(state, &asking), state.storage().clone());
    let check = blocking(move || {
        let checked = copy.check(&storage, without_missing, &mut |at| checking.report(at))?;
        copy.start_over(&checked.damaged)?;
        // The originals stay where they are, wherever they were when the snapshot was made.
        copy.belong_to(LibraryId::of(&checking.state.store().reader()?)?)?;
        Ok((copy, checked))
    });
    let (copy, checked) = state.storage().reach().judging(check).await?;
    restores.update(|restore| restore.missing = count(checked.damaged.len()));

    restores.enter(RestoreState::Switching);
    let store = state.store().clone();
    blocking(move || {
        store.exclusively(|conn| {
            // An account may have been created while the originals were read.
            if !is_unused(conn)? {
                return Err(RestoreError::NotEmpty);
            }
            store::replace(conn, &open_read_only(&copy.path)?)?;
            shrink_journal(conn);
            Ok(())
        })
    })
    .await?;
    let sealed = check_secret_key(state.store(), state.config().secret_key_file.clone()).await?;
    restores.update(|restore| restore.secrets_sealed = !sealed.is_empty());
    tracing::info!(snapshot = snapshot.name, originals = checked.originals, "restored a snapshot");
    crate::jobs::prepare(state).await;
    announce(state).await;
    Ok(())
}

/// Reading the originals for a restore, which may have been given up while a share did not answer.
struct Checking {
    state: AppState,
    /// Gone once nobody waits for it.
    asking: Weak<()>,
}

impl Checking {
    fn of(state: &AppState, asking: &Arc<()>) -> Self {
        Self { state: state.clone(), asking: Arc::downgrade(asking) }
    }

    fn report(&self, at: super::Progress) -> ControlFlow<()> {
        if self.asking.upgrade().is_none() || self.state.is_stopping() {
            return ControlFlow::Break(());
        }
        self.state.restores().update(|restore| {
            restore.checked = count(at.checked);
            restore.to_check = count(at.total);
        });
        ControlFlow::Continue(())
    }
}

/// The journal grew to the size of the database; it would keep that until the server stops.
fn shrink_journal(conn: &Connection) {
    if let Err(error) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
        tracing::warn!(%error, "cannot shrink the journal of the database");
    }
}

/// Tells everything that follows the database that it changed as a whole.
async fn announce(state: &AppState) {
    state.signed_out();
    state.jobs_queued();
    // An empty change passes on the new sequence number.
    if let Err(error) = state.change(|_| Ok(())).await {
        tracing::warn!(%error, "cannot tell clients that a snapshot was restored");
    }
}
