//! Changes the user makes. Each one is applied to the store at once and waits in a queue until the
//! server has it; when the server rejects it, its effect on the store is undone.

use elea_immich::{AssetChanges, Client, Visibility};
use elea_protocol::{
    AlbumAssets, ArchiveChange, AssetMove, AssetSelection, CaptionChange, Command, CommandRequest, FavouriteChange,
    LibraryKind, StackKeyChange,
};
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{CachedStatement, OptionalExtension, ToSql, Transaction, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::Error;
use crate::store::Collection;

/// One change to the library, naming assets by their server id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Change {
    Favorite {
        ids: Vec<String>,
        favorite: bool,
    },
    Archive {
        ids: Vec<String>,
        archived: bool,
    },
    Trash {
        ids: Vec<String>,
    },
    Restore {
        ids: Vec<String>,
    },
    /// Deletes for good, trashed or not; only for an action the user confirmed.
    Delete {
        ids: Vec<String>,
    },
    AddToAlbum {
        album: String,
        ids: Vec<String>,
    },
    RemoveFromAlbum {
        album: String,
        ids: Vec<String>,
    },
    Describe {
        id: String,
        description: String,
    },
    /// Into the shared library, or back into the user's personal one.
    Move {
        ids: Vec<String>,
        shared: bool,
    },
    /// Shows the stack of the asset as the asset, for everyone who sees the library.
    KeyPhoto {
        id: String,
    },
}

/// What a change asks an Elea server for.
#[derive(Debug)]
pub(crate) enum Request {
    Command(CommandRequest),
    /// No command: what is in the library already stays, so sending it twice does no harm.
    Move(AssetMove),
}

/// What applying a change replaced in the store, so it can be undone.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Undo {
    /// Assets, album members or the stack the change actually changed; the others were already as asked.
    changed: Vec<String>,
    /// Assets the change removed, as they were.
    removed: Vec<StoredAsset>,
}

/// A row of the assets table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
struct StoredAsset {
    key: i64,
    id: String,
    owner_id: String,
    taken_at: i64,
    utc_offset: i64,
    uploaded_at: i64,
    ratio: f64,
    thumbhash: Option<String>,
    color: i64,
    is_video: bool,
    duration_ms: Option<i64>,
    is_favorite: bool,
    visibility: String,
    is_trashed: bool,
    live_video_id: Option<String>,
    city: Option<String>,
    country: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    #[serde(default)]
    library_id: Option<String>,
    #[serde(default)]
    stack_id: Option<String>,
    #[serde(default)]
    primary_resource_id: Option<String>,
    #[serde(default)]
    server_library_id: Option<String>,
    /// What an earlier version queued is taken as dated, until a sync tells.
    #[serde(default = "dated")]
    is_dated: bool,
    /// As for `is_dated`: none until a sync tells.
    #[serde(default)]
    taken_nanos: i64,
}

fn dated() -> bool {
    true
}

const ASSET_COLUMNS: &str = "key, id, owner_id, taken_at, utc_offset, uploaded_at, ratio, thumbhash, color, is_video,
    duration_ms, is_favorite, visibility, is_trashed, live_video_id, city, country, latitude, longitude, library_id,
    stack_id, primary_resource_id, server_library_id, is_dated, taken_nanos";

impl Change {
    /// Whether the change names no asset, so there is nothing to do.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Favorite { ids, .. }
            | Self::Archive { ids, .. }
            | Self::Trash { ids }
            | Self::Restore { ids }
            | Self::Delete { ids }
            | Self::AddToAlbum { ids, .. }
            | Self::RemoveFromAlbum { ids, .. }
            | Self::Move { ids, .. } => ids.is_empty(),
            Self::Describe { .. } | Self::KeyPhoto { .. } => false,
        }
    }

    /// The change in parts naming at most `most` assets each, in order.
    pub fn split(self, most: usize) -> Vec<Self> {
        let parts = |ids: Vec<String>, make: &dyn Fn(Vec<String>) -> Self| -> Vec<Self> {
            if ids.len() <= most {
                return vec![make(ids)];
            }
            ids.chunks(most).map(|part| make(part.to_vec())).collect()
        };
        match self {
            Self::Favorite { ids, favorite } => parts(ids, &|ids| Self::Favorite { ids, favorite }),
            Self::Archive { ids, archived } => parts(ids, &|ids| Self::Archive { ids, archived }),
            Self::Trash { ids } => parts(ids, &|ids| Self::Trash { ids }),
            Self::Restore { ids } => parts(ids, &|ids| Self::Restore { ids }),
            Self::Delete { ids } => parts(ids, &|ids| Self::Delete { ids }),
            Self::AddToAlbum { album, ids } => parts(ids, &|ids| Self::AddToAlbum { album: album.clone(), ids }),
            Self::RemoveFromAlbum { album, ids } => {
                parts(ids, &|ids| Self::RemoveFromAlbum { album: album.clone(), ids })
            }
            Self::Move { ids, shared } => parts(ids, &|ids| Self::Move { ids, shared }),
            single @ (Self::Describe { .. } | Self::KeyPhoto { .. }) => vec![single],
        }
    }

    /// What to send an Elea server for the change, a command under the given id; `None` when it names something that is
    /// no Elea id, which no Elea server can know.
    pub fn request(&self, id: Uuid) -> Option<Request> {
        let assets = |ids: &[String]| ids.iter().map(|id| Uuid::parse_str(id).ok()).collect::<Option<Vec<_>>>();
        let command = match self {
            Self::Favorite { ids, favorite } => {
                Command::SetFavourite(FavouriteChange { asset_ids: assets(ids)?, favourite: *favorite })
            }
            Self::Archive { ids, archived } => {
                Command::SetArchived(ArchiveChange { asset_ids: assets(ids)?, archived: *archived })
            }
            Self::Trash { ids } => Command::Trash(AssetSelection { asset_ids: assets(ids)? }),
            Self::Restore { ids } => Command::Restore(AssetSelection { asset_ids: assets(ids)? }),
            Self::Delete { ids } => Command::DeletePermanently(AssetSelection { asset_ids: assets(ids)? }),
            Self::AddToAlbum { album, ids } => {
                Command::AddToAlbum(AlbumAssets { album_id: Uuid::parse_str(album).ok()?, asset_ids: assets(ids)? })
            }
            Self::RemoveFromAlbum { album, ids } => Command::RemoveFromAlbum(AlbumAssets {
                album_id: Uuid::parse_str(album).ok()?,
                asset_ids: assets(ids)?,
            }),
            Self::Describe { id, description } => Command::SetCaption(CaptionChange {
                asset_id: Uuid::parse_str(id).ok()?,
                caption: Some(description.trim()).filter(|text| !text.is_empty()).map(str::to_owned),
            }),
            Self::Move { ids, shared } => {
                let target = if *shared { LibraryKind::Shared } else { LibraryKind::Personal };
                return Some(Request::Move(AssetMove { asset_ids: assets(ids)?, target }));
            }
            Self::KeyPhoto { id } => Command::SetStackKey(StackKeyChange { asset_id: Uuid::parse_str(id).ok()? }),
        };
        Some(Request::Command(CommandRequest { id, command }))
    }

    /// Sends the change to an Immich server.
    pub async fn send(&self, client: &Client) -> Result<(), Error> {
        let sent = match self {
            Self::Favorite { ids, favorite } => {
                client
                    .update_assets(ids, &AssetChanges { is_favorite: Some(*favorite), ..AssetChanges::default() })
                    .await
            }
            Self::Archive { ids, archived } => {
                let visibility = if *archived { Visibility::Archive } else { Visibility::Timeline };
                client
                    .update_assets(ids, &AssetChanges { visibility: Some(visibility), ..AssetChanges::default() })
                    .await
            }
            Self::Trash { ids } => client.trash_assets(ids).await,
            Self::Restore { ids } => client.restore_assets(ids).await,
            Self::Delete { ids } => client.delete_assets_permanently(ids).await,
            Self::AddToAlbum { album, ids } => client.add_to_album(album, ids).await,
            Self::RemoveFromAlbum { album, ids } => client.remove_from_album(album, ids).await,
            Self::Describe { id, description } => {
                let changes = AssetChanges { description: Some(description.clone()), ..AssetChanges::default() };
                client.update_assets(std::slice::from_ref(id), &changes).await
            }
            // Immich has one library per user, and its stacks are not synced.
            Self::Move { .. } | Self::KeyPhoto { .. } => return Err(Error::Unsupported),
        };
        Ok(sent?)
    }

    /// Applies the change to the store and returns what it replaced. Applying it again changes
    /// nothing more.
    pub fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<Undo> {
        let mut undo = Undo::default();
        match self {
            Self::Favorite { ids, favorite } => {
                let sql = "UPDATE assets SET is_favorite = ?2 WHERE id = ?1 AND is_favorite != ?2";
                undo.changed = changed(transaction, sql, ids, |run, id| run.execute(params![id, favorite]))?;
            }
            Self::Archive { ids, archived } => {
                let (from, to) = visibilities(*archived);
                let sql = "UPDATE assets SET visibility = ?3 WHERE id = ?1 AND visibility = ?2";
                undo.changed = changed(transaction, sql, ids, |run, id| run.execute(params![id, from, to]))?;
            }
            Self::Trash { ids } => {
                let sql = "UPDATE assets SET is_trashed = 1 WHERE id = ?1 AND is_trashed = 0";
                undo.changed = changed(transaction, sql, ids, |run, id| run.execute([id]))?;
            }
            Self::Restore { ids } => {
                let sql = "UPDATE assets SET is_trashed = 0 WHERE id = ?1 AND is_trashed = 1";
                undo.changed = changed(transaction, sql, ids, |run, id| run.execute([id]))?;
            }
            Self::Delete { ids } => {
                let mut select =
                    transaction.prepare_cached(&format!("SELECT {ASSET_COLUMNS} FROM assets WHERE id = ?1"))?;
                let mut delete = transaction.prepare_cached("DELETE FROM assets WHERE id = ?1")?;
                for id in ids {
                    if let Some(row) = select.query_row([id], read_asset).optional()? {
                        delete.execute([id])?;
                        undo.removed.push(row);
                    }
                }
            }
            Self::AddToAlbum { album, ids } => {
                let collection = Collection::Album(album).key();
                let sql = "INSERT OR IGNORE INTO members (asset_id, collection) VALUES (?1, ?2)";
                undo.changed = changed(transaction, sql, ids, |run, id| run.execute([id, &collection]))?;
            }
            Self::RemoveFromAlbum { album, ids } => {
                let collection = Collection::Album(album).key();
                let sql = "DELETE FROM members WHERE asset_id = ?1 AND collection = ?2";
                undo.changed = changed(transaction, sql, ids, |run, id| run.execute([id, &collection]))?;
            }
            // The description lives on the server; details show the pending one meanwhile.
            Self::Describe { .. } => {}
            Self::Move { ids, shared } => {
                let kind = if *shared { "shared" } else { "personal" };
                let library: Option<String> = transaction
                    .prepare_cached("SELECT id FROM libraries WHERE kind = ?1")?
                    .query_row([kind], |row| row.get(0))
                    .optional()?;
                // Without the library the assets show where the server has them.
                if let Some(library) = library {
                    let sql = "UPDATE assets SET library_id = ?2 WHERE id = ?1 AND library_id != ?2";
                    undo.changed = changed(transaction, sql, ids, |run, id| run.execute([id, &library]))?;
                }
            }
            Self::KeyPhoto { id } => {
                let sql = "UPDATE stacks SET key_asset_id = ?1
                    WHERE id = (SELECT stack_id FROM assets WHERE id = ?1) AND key_asset_id != ?1 RETURNING id";
                undo.changed.extend(
                    transaction.prepare_cached(sql)?.query_row([id], |row| row.get::<_, String>(0)).optional()?,
                );
            }
        }
        Ok(undo)
    }

    /// Puts back what `apply` replaced.
    pub fn undo(&self, transaction: &Transaction<'_>, undo: &Undo) -> rusqlite::Result<()> {
        let ids = &undo.changed;
        match self {
            Self::Favorite { favorite, .. } => {
                let sql = "UPDATE assets SET is_favorite = ?2 WHERE id = ?1";
                changed(transaction, sql, ids, |run, id| run.execute(params![id, !favorite]))?;
            }
            Self::Archive { archived, .. } => {
                let (to, from) = visibilities(*archived);
                let sql = "UPDATE assets SET visibility = ?3 WHERE id = ?1 AND visibility = ?2";
                changed(transaction, sql, ids, |run, id| run.execute(params![id, from, to]))?;
            }
            Self::Trash { .. } => {
                changed(transaction, "UPDATE assets SET is_trashed = 0 WHERE id = ?1", ids, |run, id| {
                    run.execute([id])
                })?;
            }
            Self::Restore { .. } => {
                changed(transaction, "UPDATE assets SET is_trashed = 1 WHERE id = ?1", ids, |run, id| {
                    run.execute([id])
                })?;
            }
            Self::Delete { .. } => {
                let mut insert = transaction.prepare_cached(&format!(
                    "INSERT OR IGNORE INTO assets ({ASSET_COLUMNS})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19,
                        ?20, ?21, ?22, ?23, ?24, ?25)"
                ))?;
                for row in &undo.removed {
                    insert.execute(params![
                        row.key,
                        row.id,
                        row.owner_id,
                        row.taken_at,
                        row.utc_offset,
                        row.uploaded_at,
                        row.ratio,
                        row.thumbhash,
                        row.color,
                        row.is_video,
                        row.duration_ms,
                        row.is_favorite,
                        row.visibility,
                        row.is_trashed,
                        row.live_video_id,
                        row.city,
                        row.country,
                        row.latitude,
                        row.longitude,
                        row.library_id,
                        row.stack_id,
                        row.primary_resource_id,
                        // Queued before the store knew the difference.
                        row.server_library_id.as_ref().or(row.library_id.as_ref()),
                        row.is_dated,
                        row.taken_nanos,
                    ])?;
                }
            }
            Self::AddToAlbum { album, .. } => {
                let collection = Collection::Album(album).key();
                let sql = "DELETE FROM members WHERE asset_id = ?1 AND collection = ?2";
                changed(transaction, sql, ids, |run, id| run.execute([id, &collection]))?;
            }
            Self::RemoveFromAlbum { album, .. } => {
                let collection = Collection::Album(album).key();
                let sql = "INSERT OR IGNORE INTO members (asset_id, collection) VALUES (?1, ?2)";
                changed(transaction, sql, ids, |run, id| run.execute([id, &collection]))?;
            }
            Self::Describe { .. } => {}
            Self::Move { ids, .. } => {
                let sql = "UPDATE assets SET library_id = server_library_id WHERE id = ?1";
                changed(transaction, sql, ids, |run, id| run.execute([id]))?;
            }
            Self::KeyPhoto { .. } => {
                let sql = "UPDATE stacks SET key_asset_id = server_key_asset_id WHERE id = ?1";
                changed(transaction, sql, ids, |run, id| run.execute([id]))?;
            }
        }
        Ok(())
    }
}

/// The visibility an archive change moves assets from and to.
fn visibilities(archived: bool) -> (&'static str, &'static str) {
    if archived { ("timeline", "archive") } else { ("archive", "timeline") }
}

/// Prepares `sql` once, runs it for each id and returns the ids whose run changed a row.
fn changed(
    transaction: &Transaction<'_>,
    sql: &str,
    ids: &[String],
    run: impl Fn(&mut CachedStatement<'_>, &str) -> rusqlite::Result<usize>,
) -> rusqlite::Result<Vec<String>> {
    let mut statement = transaction.prepare_cached(sql)?;
    let mut changed = Vec::new();
    for id in ids {
        if run(&mut statement, id)? > 0 {
            changed.push(id.clone());
        }
    }
    Ok(changed)
}

fn read_asset(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredAsset> {
    Ok(StoredAsset {
        key: row.get(0)?,
        id: row.get(1)?,
        owner_id: row.get(2)?,
        taken_at: row.get(3)?,
        utc_offset: row.get(4)?,
        uploaded_at: row.get(5)?,
        ratio: row.get(6)?,
        thumbhash: row.get(7)?,
        color: row.get(8)?,
        is_video: row.get(9)?,
        duration_ms: row.get(10)?,
        is_favorite: row.get(11)?,
        visibility: row.get(12)?,
        is_trashed: row.get(13)?,
        live_video_id: row.get(14)?,
        city: row.get(15)?,
        country: row.get(16)?,
        latitude: row.get(17)?,
        longitude: row.get(18)?,
        library_id: row.get(19)?,
        stack_id: row.get(20)?,
        primary_resource_id: row.get(21)?,
        server_library_id: row.get(22)?,
        is_dated: row.get(23)?,
        taken_nanos: row.get(24)?,
    })
}

/// Changes and their undo data are kept as JSON.
fn to_json(value: &impl Serialize, out: Assign<'_>) -> rusqlite::Result<()> {
    let json =
        serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    out.assign_transient_text(json)
}

fn from_json<T: for<'de> Deserialize<'de>>(value: ValueRef<'_>) -> FromSqlResult<T> {
    serde_json::from_str(value.as_str()?).map_err(|error| FromSqlError::Other(Box::new(error)))
}

impl ToSql for Change {
    fn to_sql(&self, out: Assign<'_>) -> rusqlite::Result<()> {
        to_json(self, out)
    }
}

impl FromSql for Change {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        from_json(value)
    }
}

impl ToSql for Undo {
    fn to_sql(&self, out: Assign<'_>) -> rusqlite::Result<()> {
        to_json(self, out)
    }
}

impl FromSql for Undo {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        from_json(value)
    }
}
