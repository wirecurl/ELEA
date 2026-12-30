//! One run of a source's import.
//!
//! A run lists every asset of the Immich account, since Immich does not move an asset's `updatedAt` when its
//! description changes. It downloads only what it has not imported yet: an original whose Immich checksum is new, a
//! Live Photo video it has not seen. Files go through [`ingest`] with the Immich id as key into the personal library
//! of the source's user, so pairs, duplicates and contribution rules work as for any upload. Then favourite, archive
//! state and caption are copied, each only while the Elea asset still has the value the import last set.
//!
//! Then the albums the account owns become albums of the user. Assets are only ever added, each once, so one the user
//! took out stays out; the name follows Immich while the album still has the name the import gave it, and an album
//! the user deleted is not made again.
//!
//! A failing asset or album is recorded and tried again in the next run; it does not stop the run. An admin may stop
//! it between two assets or albums; the next run starts over and skips what came in already.

use std::fmt;
use std::io;

use elea_immich::{Album, AssetKind, Client, OwnedAsset, Visibility};
use elea_media::is_camera_text;
use elea_protocol::ResourceRole;
use rusqlite::Connection;
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use url::Url;
use uuid::Uuid;

use crate::db;
use crate::db::immich::{CopiedAlbum, Counts, End, Fields, Imported, Source};
use crate::db::keys::{Key, KeyKind};
use crate::error::Error;
use crate::ingest::{ClientFacts, ImmichKey, Uploader, ingest};
use crate::jobs::{JobError, Priority};
use crate::originals::reach::{self, Away};
use crate::state::AppState;
use crate::storage::{Sha256, StageError, StagedFile};
use crate::validate;

/// The largest original the import takes.
const MAX_ORIGINAL: u64 = 64 << 30;
/// How far a download may run ahead of staging, in bytes.
const PIPE: usize = 256 * 1024;

/// Runs the import of `source`. A source deleted before or during the run ends it without an error.
pub async fn run(state: &AppState, source: Uuid) -> Result<(), JobError> {
    let Some(source) = state.store().read(move |conn| Ok::<_, Error>(db::immich::get(conn, source)?)).await? else {
        return Ok(());
    };
    let (id, now) = (source.id, db::now());
    if !state.store().write(move |tx| Ok::<_, Error>(db::immich::start_run(tx, id, now)?)).await? {
        return Ok(());
    }
    let mut run = Run { state, source, counts: Counts::default(), last_error: None };
    let result = run.all().await;
    let (end, last_error) = match result {
        Err(RunError::Gone) => return Ok(()),
        // The run is not over: the job starts it again once they are back.
        Err(RunError::Away) => return Err(Away.into()),
        Err(RunError::Stopped) => (End::Stopped, run.last_error.take()),
        Ok(()) => (End::Through, run.last_error.take()),
        Err(error) => {
            run.save(Some(error.to_string()), Some((End::Through, db::now()))).await?;
            return Err(JobError::from(error));
        }
    };
    run.save(last_error, Some((end, db::now()))).await?;
    Ok(())
}

struct Run<'a> {
    state: &'a AppState,
    source: Source,
    counts: Counts,
    /// The last asset or album that failed, with why.
    last_error: Option<String>,
}

impl Run<'_> {
    async fn all(&mut self) -> Result<(), RunError> {
        let key = super::stored_key(self.state.secrets(), &self.source).await.map_err(RunError::Key)?;
        let base = Url::parse(&self.source.base_url).map_err(|_| RunError::Address)?;
        let client = super::connect(base, key).await.map_err(RunError::Refused)?;
        let account = client.current_user().await?;
        if account.id != self.source.immich_user_id {
            return Err(RunError::AccountChanged);
        }
        self.count(&client).await?;
        let mut page = Some(1);
        while let Some(number) = page {
            let found = client.assets_page(number).await?;
            for asset in found.assets.iter().filter(|asset| asset.owner_id == account.id) {
                self.go_on().await?;
                self.asset(&client, asset).await?;
            }
            page = found.next;
        }
        match client.albums().await {
            Ok(albums) => {
                for album in albums.iter().filter(|album| album.owner_id.as_deref() == Some(account.id.as_str())) {
                    self.go_on().await?;
                    self.album(&client, album).await?;
                }
            }
            Err(error) => self.album_failed("albums", &error),
        }
        Ok(())
    }

    /// Records how many assets there are to go through. Without the number the run goes on, only without a total.
    async fn count(&self, client: &Client) -> Result<(), RunError> {
        match client.visible_asset_count().await {
            Ok(total) => {
                let id = self.source.id;
                self.state.store().write(move |tx| Ok::<_, Error>(db::immich::record_total(tx, id, total)?)).await?;
            }
            Err(error) => tracing::warn!(source = %self.source.id, %error, "Immich did not say how many assets it has"),
        }
        Ok(())
    }

    /// Fails with [`RunError::Stopped`] once an admin asked the run to stop.
    async fn go_on(&self) -> Result<(), RunError> {
        let id = self.source.id;
        let stop = self.state.store().read(move |conn| Ok::<_, Error>(db::immich::stop_requested(conn, id)?)).await?;
        if stop { Err(RunError::Stopped) } else { Ok(()) }
    }

    async fn album(&mut self, client: &Client, album: &Album) -> Result<(), RunError> {
        let mut members = Vec::new();
        let mut page = Some(1);
        while let Some(number) = page {
            match client.album_assets_page(&album.id, number).await {
                Ok(found) => {
                    members.extend(found.assets.into_iter().map(|asset| asset.id));
                    page = found.next;
                }
                Err(error) => {
                    self.album_failed(&format!("album {}", album.id), &error);
                    return Ok(());
                }
            }
        }
        let name = validate::display_name(&album.name, "invalid_album_name").ok();
        let (source, user, immich_id, now) = (self.source.id, self.source.user, album.id.clone(), db::now());
        let copied = self
            .state
            .change(move |tx| copy_album(tx, source, user, &immich_id, name.as_deref(), &members, now))
            .await?;
        match copied {
            Copied::Done => Ok(()),
            Copied::Gone => Err(RunError::Gone),
            Copied::Unnamed => {
                self.album_failed(&format!("album {}", album.id), &"its name is empty or too long");
                Ok(())
            }
        }
    }

    fn album_failed(&mut self, what: &str, error: &dyn fmt::Display) {
        tracing::warn!(source = %self.source.id, what, %error, "an Immich album could not be copied");
        self.last_error = Some(format!("{what}: {error}"));
    }

    async fn asset(&mut self, client: &Client, asset: &OwnedAsset) -> Result<(), RunError> {
        // Hidden assets are the videos of Live Photos, which come with their photo; locked ones are kept private.
        if !matches!(asset.visibility, Visibility::Timeline | Visibility::Archive) {
            return Ok(());
        }
        let (source, user, immich_id) = (self.source.id, self.source.user, asset.id.clone());
        let id = immich_id.clone();
        let before =
            self.state.store().read(move |conn| Ok::<_, Error>(db::immich::imported(conn, source, &id)?)).await?;
        let mut imported = before.clone();
        let error = match self.fetch(client, asset, &mut imported).await {
            // Every asset after this one would fail as well.
            Err(AssetError::Stage(StageError::Full) | AssetError::Ingest(Error::InsufficientStorage)) => {
                return Err(RunError::Full);
            }
            Err(AssetError::Stage(error)) if reach::is_away(&error) => return Err(RunError::Away),
            Err(AssetError::Ingest(error)) if reach::is_away(&error) => return Err(RunError::Away),
            Ok(true) => {
                self.counts.imported += 1;
                None
            }
            Ok(false) => {
                self.counts.skipped += 1;
                None
            }
            Err(error) => {
                self.counts.failed += 1;
                tracing::warn!(source = %source, immich_id, %error, "an Immich asset could not be imported");
                self.last_error = Some(format!("asset {immich_id}: {error}"));
                Some(error.to_string())
            }
        };
        let fields = Fields {
            favourite: asset.is_favorite,
            archived: asset.visibility == Visibility::Archive,
            caption: asset.description.clone().filter(|text| !is_camera_text(text)),
            rating: asset.rating,
        };
        let (counts, last_error) = (self.counts, self.last_error.clone());
        let recorded = self
            .state
            .change(move |tx| {
                if !db::immich::record_asset(tx, source, &immich_id, &imported, &fields, error.as_deref())? {
                    return Ok(false);
                }
                apply(tx, source, user, &immich_id)?;
                db::immich::record_run(tx, source, counts, last_error.as_deref(), None)?;
                Ok(true)
            })
            .await?;
        if recorded { Ok(()) } else { Err(RunError::Gone) }
    }

    /// Imports the asset's files that `imported` lacks and notes each in it. Returns whether anything was imported.
    async fn fetch(&self, client: &Client, asset: &OwnedAsset, imported: &mut Imported) -> Result<bool, AssetError> {
        let mut fetched = false;
        if imported.checksum.as_deref() != Some(&asset.checksum) {
            let role = match asset.kind {
                Some(AssetKind::Image) => ResourceRole::Photo,
                Some(AssetKind::Video) => ResourceRole::Video,
                None => return Err(AssetError::NotMedia),
            };
            let created_at = OffsetDateTime::from_unix_timestamp(asset.file_created_at.as_second()).ok();
            fetched = self.ingest(client, &asset.id, &asset.id, role, asset.file_name.clone(), created_at).await?;
            imported.checksum = Some(asset.checksum.clone());
        }
        if let Some(video) = &asset.live_video_id
            && imported.live_video_id.as_ref() != Some(video)
        {
            // Without the photo's asset, which the user may have deleted, the video would make an invisible one.
            if self.has_asset(&asset.id).await? {
                let file_name = client.asset(video).await?.file_name;
                fetched |= self.ingest(client, video, &asset.id, ResourceRole::PairedVideo, file_name, None).await?;
            }
            imported.live_video_id = Some(video.clone());
        }
        Ok(fetched)
    }

    /// Downloads the original of Immich asset `id` and ingests it under the key of Immich asset `key`. Returns false
    /// for one the user deleted for good, which an import does not bring back.
    async fn ingest(
        &self,
        client: &Client,
        id: &str,
        key: &str,
        role: ResourceRole,
        file_name: String,
        created_at: Option<OffsetDateTime>,
    ) -> Result<bool, AssetError> {
        let staged = self.download(client, id).await?;
        if self.deleted(staged.sha256()).await? {
            return Ok(false);
        }
        let facts = ClientFacts {
            role,
            original_filename: Some(file_name),
            created_at,
            device_local_id: None,
            cloud_id: None,
            immich: Some(ImmichKey { source: self.source.id, id: key.to_owned() }),
            camera_photo: None,
            library: None,
        };
        let uploader = Uploader { user: self.source.user, device: None };
        ingest(self.state, staged, uploader, facts, Priority::Backlog).await.map_err(AssetError::Ingest)?;
        Ok(true)
    }

    async fn deleted(&self, sha256: Sha256) -> Result<bool, AssetError> {
        let user = self.source.user;
        self.state
            .store()
            .read(move |conn| {
                Ok::<_, Error>(
                    db::deleted_files::contains(conn, user, sha256)?
                        && db::resources::asset_with_blob(conn, user, sha256)?.is_none(),
                )
            })
            .await
            .map_err(AssetError::Ingest)
    }

    /// Streams the original into staging. A download that breaks off is an error, never a shorter file.
    async fn download(&self, client: &Client, id: &str) -> Result<StagedFile, AssetError> {
        let mut download = client.original(id).await?;
        let (mut writer, reader) = tokio::io::duplex(PIPE);
        let pump = async move {
            while let Some(chunk) = download.chunk().await? {
                writer.write_all(&chunk).await.map_err(AssetError::Io)?;
            }
            writer.shutdown().await.map_err(AssetError::Io)
        };
        let (staged, pumped) = tokio::join!(self.state.storage().stage(reader, MAX_ORIGINAL), pump);
        // Staging stops reading at the limit, which breaks the pump's pipe, so its error comes first.
        let staged = staged.map_err(AssetError::Stage)?;
        pumped?;
        Ok(staged)
    }

    async fn has_asset(&self, immich_id: &str) -> Result<bool, AssetError> {
        let key = immich_key(self.source.id, immich_id);
        let user = self.source.user;
        let found = self.state.store().read(move |conn| Ok::<_, Error>(db::keys::find(conn, user, &key)?)).await;
        Ok(matches!(found.map_err(AssetError::Ingest)?, Some((_, true))))
    }

    async fn save(&self, last_error: Option<String>, end: Option<(End, i64)>) -> Result<(), Error> {
        let (id, counts) = (self.source.id, self.counts);
        self.state
            .store()
            .write(move |tx| Ok::<_, Error>(db::immich::record_run(tx, id, counts, last_error.as_deref(), end)?))
            .await
    }
}

fn immich_key(source: Uuid, immich_id: &str) -> Key {
    Key { kind: KeyKind::Immich, scope: source.to_string(), value: immich_id.to_owned() }
}

/// Copies Immich's fields onto the Elea asset behind `immich_id`, field by field while the import owns it.
fn apply(conn: &Connection, source: Uuid, user: Uuid, immich_id: &str) -> Result<(), Error> {
    let Some((asset, true)) = db::keys::find(conn, user, &immich_key(source, immich_id))? else {
        return Ok(());
    };
    let Some(wanted) = combine(db::immich::wanted(conn, source, asset)?) else {
        return Ok(());
    };
    let applied = db::immich::applied(conn, source, asset)?;
    let current = db::immich::fields(conn, asset)?;
    let (next, owned) = merge(&current, &applied.clone().unwrap_or_default(), &wanted);
    if next != current {
        db::immich::set_fields(conn, asset, &current, &next)?;
    }
    if applied.as_ref() != Some(&owned) {
        db::immich::set_applied(conn, source, asset, &owned)?;
    }
    Ok(())
}

enum Copied {
    Done,
    /// The source was deleted.
    Gone,
    /// The album is new and its name not one Elea takes.
    Unnamed,
}

/// Copies the album with the Immich ids of its assets into the user's album, which it makes the first time.
fn copy_album(
    conn: &Connection,
    source: Uuid,
    user: Uuid,
    immich_id: &str,
    name: Option<&str>,
    members: &[String],
    now: i64,
) -> Result<Copied, Error> {
    if db::immich::owner(conn, source)?.is_none() {
        return Ok(Copied::Gone);
    }
    let album = match db::immich::album(conn, source, immich_id)? {
        Some(CopiedAlbum { album: None, .. }) => return Ok(Copied::Done),
        Some(CopiedAlbum { album: Some(album), name: applied }) => {
            if let Some(name) = name
                && name != applied
                && db::albums::name(conn, album)?.is_some_and(|current| current == applied || current == name)
            {
                db::albums::rename(conn, album, name)?;
                db::immich::record_album(conn, source, immich_id, album, name)?;
            }
            album
        }
        None => {
            let Some(name) = name else {
                return Ok(Copied::Unnamed);
            };
            let album = Uuid::now_v7();
            db::albums::create(conn, user, album, name, now)?;
            db::immich::record_album(conn, source, immich_id, album, name)?;
            album
        }
    };
    for member in members {
        if db::immich::album_took(conn, source, immich_id, member)? {
            continue;
        }
        // An asset not imported yet, or one the user deleted, is looked for again in the next run.
        let Some((asset, true)) = db::keys::find(conn, user, &immich_key(source, member))? else {
            continue;
        };
        // The RAW and the JPEG of a pair are one asset; once it went in, the user may have taken it out.
        if !db::immich::album_took_asset(conn, source, immich_id, asset)? {
            db::albums::add(conn, user, None, album, &[asset], now)?;
        }
        db::immich::record_album_asset(conn, source, immich_id, member)?;
    }
    Ok(Copied::Done)
}

/// The fields of one Elea asset that stands for several Immich assets: a favourite if any is, archived if all are,
/// the first caption, the most stars.
fn combine(fields: Vec<Fields>) -> Option<Fields> {
    if fields.is_empty() {
        return None;
    }
    let archived = fields.iter().all(|fields| fields.archived);
    let favourite = fields.iter().any(|fields| fields.favourite);
    let rating = fields.iter().filter_map(|fields| fields.rating).max();
    let caption = fields.into_iter().find_map(|fields| fields.caption);
    Some(Fields { favourite, archived, caption, rating })
}

/// The asset's fields after the import, and what the import then owns. A field takes Immich's value while it is
/// still what the import last set (the default before it set anything) or already equal to it; otherwise the user
/// changed it in Elea, and it stays.
fn merge(current: &Fields, applied: &Fields, wanted: &Fields) -> (Fields, Fields) {
    let (favourite, owned_favourite) = take(&current.favourite, &applied.favourite, &wanted.favourite);
    let (archived, owned_archived) = take(&current.archived, &applied.archived, &wanted.archived);
    let (caption, owned_caption) = take(&current.caption, &applied.caption, &wanted.caption);
    // Without stars in Immich, those somebody chose go; an asset for which nobody did keeps the ones of its file.
    let wanted_rating = wanted.rating.or(current.rating.map(|_| 0));
    let (rating, owned_rating) = take(&current.rating, &applied.rating, &wanted_rating);
    (
        Fields { favourite, archived, caption, rating },
        Fields { favourite: owned_favourite, archived: owned_archived, caption: owned_caption, rating: owned_rating },
    )
}

fn take<T: PartialEq + Clone>(current: &T, applied: &T, wanted: &T) -> (T, T) {
    if current == applied || current == wanted {
        (wanted.clone(), wanted.clone())
    } else {
        (current.clone(), applied.clone())
    }
}

/// Why a run stopped.
#[derive(Debug)]
enum RunError {
    /// The source was deleted while the run went on.
    Gone,
    /// An admin asked the run to stop.
    Stopped,
    /// Too little space is left for more originals.
    Full,
    /// The originals are out of reach.
    Away,
    Key(super::KeyError),
    Address,
    Refused(crate::outgoing::Refused),
    AccountChanged,
    Immich(elea_immich::Error),
    Store(Error),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("the source was deleted"),
            Self::Stopped => f.write_str("an admin stopped the run"),
            Self::Full => f.write_str("too little space is left on the server's disk"),
            Self::Away => Away.fmt(f),
            Self::Key(error) => error.fmt(f),
            Self::Address => f.write_str("the stored address is malformed"),
            Self::Refused(error) => error.fmt(f),
            Self::AccountChanged => f.write_str("the API key belongs to another Immich account than before"),
            Self::Immich(error) => error.fmt(f),
            Self::Store(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RunError {}

impl From<elea_immich::Error> for RunError {
    fn from(error: elea_immich::Error) -> Self {
        Self::Immich(error)
    }
}

impl From<Error> for RunError {
    fn from(error: Error) -> Self {
        Self::Store(error)
    }
}

/// Why one asset could not be imported.
#[derive(Debug)]
enum AssetError {
    NotMedia,
    Immich(elea_immich::Error),
    Io(io::Error),
    Stage(StageError),
    Ingest(Error),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotMedia => f.write_str("it is neither a photo nor a video"),
            Self::Immich(error) => error.fmt(f),
            Self::Io(error) => write!(f, "the download broke off: {error}"),
            Self::Stage(error) => error.fmt(f),
            Self::Ingest(error) => error.fmt(f),
        }
    }
}

impl From<elea_immich::Error> for AssetError {
    fn from(error: elea_immich::Error) -> Self {
        Self::Immich(error)
    }
}

#[cfg(test)]
mod tests;
