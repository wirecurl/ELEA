//! What the server tells of albums beyond the sync: those shared with the user and those that fill themselves, and what
//! others put into the user's own. An asset the user sees through an album alone never becomes one of the library's.

use std::sync::atomic::Ordering;

use elea_protocol::{Album, AlbumAsset, AlbumItem, AlbumRole, AssetKind};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{COLUMNS, List, Store, albums, asset_row, average_color, json_list, lock, replay};
use crate::error::Result;
use crate::model::{AlbumEntry, AssetRow, flags};

/// The key of the first entry; those before are of assets. Apart for good, since assets count up from one, and the
/// highest the interface can take: QML holds keys as doubles, which are exact up to twice this.
pub(crate) const ENTRY_KEYS: i64 = 1 << 52;

/// How long an album nobody opens is taken to be as it was read, unless the list of albums tells otherwise.
const READ_KEEPS: i64 = 24 * 3600;

/// The condition for the sync to leave out what is in an album `l`, also of the user's own libraries.
pub(crate) const NOT_SYNCED: &str = "(l.role <> 'owner' OR l.is_smart = 1)";

/// The condition for an album `l` to hold more than the sync brings.
pub(super) const BEYOND_SYNC: &str = "(l.role <> 'owner' OR l.is_smart = 1 OR l.members > 0)";

/// The condition for an entry `o` to be one the user sees through the album `?1` alone.
pub(super) const SEEN_THROUGH: &str = "o.album_id = ?1 AND o.is_listed = 1 AND o.is_shown = 1 AND o.in_library = 0
    AND NOT EXISTS (SELECT 1 FROM assets s WHERE s.id = o.asset_id)";

/// An asset the user sees through an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SeenAsset {
    pub album: String,
    pub id: String,
    pub is_video: bool,
    pub is_live: bool,
    pub thumbhash: Option<String>,
}

/// What keeping something the server told changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kept {
    pub changed: bool,
    /// Assets of others may be out of the user's sight now, and with them the right to keep their pictures.
    pub removed: bool,
}

/// One reading of what is in an album. A change of the user's that the server gets after it began ends it: what the
/// server answered may be from before.
#[derive(Debug)]
pub(crate) struct Reading {
    album: String,
    epoch: i64,
}

impl Reading {
    pub fn album(&self) -> &str {
        &self.album
    }

    /// Whether the album is still there and holds what it did when the reading began, but for what others did.
    fn counts(&self, transaction: &Transaction<'_>) -> rusqlite::Result<bool> {
        transaction
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM online_albums WHERE id = ?1)
                    AND NOT EXISTS (SELECT 1 FROM sent_to_albums WHERE album_id = ?1 AND epoch > ?2)",
            )?
            .query_row(params![self.album, self.epoch], |row| row.get(0))
    }
}

/// What an entry `o` seen through its album is as a row of the timeline, in place of [`super::COLUMNS`].
pub(super) fn seen_columns() -> String {
    format!(
        "o.number + {ENTRY_KEYS}, o.taken_at, IFNULL(1.0 * o.width / NULLIF(o.height, 0), 1.0), o.color, 0, o.is_video,
            o.is_live, 0, 0, o.duration_ms, o.thumbhash, 0, 0, 0,
            {} + o.can_remove * {} + o.can_save * {}",
        flags::ALBUM_ONLY,
        flags::REMOVABLE,
        flags::SAVABLE
    )
}

impl Store {
    /// Replaces the list of albums by the one the server told `user` and the refresh of `epoch`. What is in an album that
    /// is no longer there goes with it. A list from before the one that is kept changes nothing.
    pub fn keep_albums(&self, told: &[Album], user: &str, epoch: i64) -> Result<Kept> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let as_of = told.first().and_then(|album| album.as_of);
        let is_older: Option<bool> =
            transaction.query_row("SELECT ?1 < MAX(as_of) FROM online_albums", [as_of], |row| row.get(0))?;
        if is_older == Some(true) {
            return Ok(Kept::default());
        }
        let let_go = List::Albums.let_go(&transaction, epoch)?;
        let ids: Vec<String> = told.iter().map(|album| album.id.to_string()).collect();
        let mut removed = transaction.execute(
            "DELETE FROM online_albums WHERE id NOT IN (SELECT value FROM json_each(?1))",
            [json_list(&ids)],
        )? > 0;
        let mut changed = removed;
        let now = self.epoch.load(Ordering::SeqCst);
        for album in told {
            if put_album(&transaction, album, user, epoch)? {
                changed = true;
                transaction.execute(
                    "INSERT OR REPLACE INTO told_albums (album_id, epoch) VALUES (?1, ?2)",
                    params![album.id.to_string(), now],
                )?;
            }
        }
        // Nobody is left in the album who could have added something.
        removed |= transaction.execute(
            &format!(
                "DELETE FROM online_entries WHERE is_listed = 1
                 AND album_id IN (SELECT l.id FROM online_albums l WHERE NOT {BEYOND_SYNC})"
            ),
            [],
        )? > 0;
        transaction.execute(
            &format!(
                "UPDATE online_albums AS l SET read_at = NULL, others = NULL, others_as_of = NULL WHERE NOT {BEYOND_SYNC}"
            ),
            [],
        )?;
        transaction.execute("UPDATE online_albums SET as_of = ?1", [as_of])?;
        if as_of.is_none() {
            transaction.execute("UPDATE online_albums SET others = NULL, others_as_of = NULL", [])?;
        }
        if changed {
            keep_covers(&transaction)?;
            removed |= transaction.execute(
                "DELETE FROM online_entries WHERE is_listed = 0 AND NOT EXISTS (
                    SELECT 1 FROM online_albums l
                    WHERE l.id = album_id AND l.cover_asset_id = asset_id AND l.is_cover_in_library = 0)",
                [],
            )? > 0;
        }
        transaction.commit()?;
        Ok(Kept { changed: changed || removed || let_go, removed })
    }

    /// To be called before the server is asked what is in the album. `None` when the sync brings all of it or the user
    /// has no such album.
    pub fn begin_reading(&self, album: &str) -> Result<Option<Reading>> {
        let reading = Reading { album: album.to_owned(), epoch: self.epoch.fetch_add(1, Ordering::SeqCst) };
        Ok(self.is_beyond_sync(album)?.then_some(reading))
    }

    /// Keeps a page of what is in the album, adding the ids to `seen`; `None` when the reading no longer counts.
    /// `taken_at` is the time of the asset before, which one without a time follows.
    pub fn keep_entries(
        &self,
        reading: &Reading,
        items: &[AlbumItem],
        user: &str,
        seen: &mut Vec<String>,
        taken_at: &mut Option<i64>,
    ) -> Result<Option<Kept>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        if !reading.counts(&transaction)? {
            return Ok(None);
        }
        let album = &reading.album;
        let made: i64 =
            transaction.query_row("SELECT created_at FROM online_albums WHERE id = ?1", [album], |row| row.get(0))?;
        let mut changed = false;
        for item in items {
            let own = match &item.asset {
                AlbumAsset::Library(asset) => asset.capture.as_ref().map(|capture| capture.local),
                AlbumAsset::Album(shared) => shared.picture.captured_local,
            };
            let own = own.map(|local| local.assume_utc().unix_timestamp());
            let at = own.or(*taken_at).unwrap_or(made);
            *taken_at = Some(at);
            let (id, is_new) = put_entry(&transaction, album, item, user, at, own.is_some())?;
            changed |= is_new;
            seen.push(id);
        }
        transaction.commit()?;
        Ok(Some(Kept { changed, removed: false }))
    }

    /// After the last page of an album: what none of them brought is gone. `None` when the reading no longer counts.
    pub fn keep_read(&self, reading: &Reading, seen: &[String], now: i64) -> Result<Option<Kept>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        if !reading.counts(&transaction)? {
            return Ok(None);
        }
        let album = &reading.album;
        let removed = transaction.execute(
            "DELETE FROM online_entries
             WHERE album_id = ?1 AND is_listed = 1 AND asset_id NOT IN (SELECT value FROM json_each(?2))",
            params![album, json_list(seen)],
        )? > 0;
        let was_read: bool =
            transaction
                .query_row("SELECT read_at IS NOT NULL FROM online_albums WHERE id = ?1", [album], |row| row.get(0))?;
        // What the list told since the reading began may not be in what it brought.
        transaction.execute(
            "UPDATE online_albums SET read_at = ?2,
                is_stale = EXISTS (SELECT 1 FROM told_albums WHERE album_id = ?1 AND epoch > ?3)
             WHERE id = ?1",
            params![album, now, reading.epoch],
        )?;
        if removed {
            // It may still be the cover of the album.
            keep_covers(&transaction)?;
        }
        replay(&transaction)?;
        transaction.commit()?;
        Ok(Some(Kept { changed: removed || !was_read, removed }))
    }

    /// Keeps in which order the assets with these `ids` came into the album, the last one first. `None` when the reading
    /// no longer counts.
    pub fn keep_added(&self, reading: &Reading, ids: &[String]) -> Result<Option<Kept>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        if !reading.counts(&transaction)? {
            return Ok(None);
        }
        let changed = transaction.execute(
            "UPDATE online_entries SET added_place = told.key FROM json_each(?2) told
             WHERE album_id = ?1 AND asset_id = told.value AND added_place IS NOT told.key",
            params![reading.album, json_list(ids)],
        )? > 0;
        transaction.commit()?;
        Ok(Some(Kept { changed, removed: false }))
    }

    /// Forgets an album the server says is not there for the user.
    pub fn forget_album(&self, album: &str) -> Result<Kept> {
        let gone = lock(&self.writer).execute("DELETE FROM online_albums WHERE id = ?1", [album])? > 0;
        Ok(Kept { changed: gone, removed: gone })
    }

    /// Whether the server has to be asked for what is in the album, since the sync does not bring all of it.
    fn is_beyond_sync(&self, album: &str) -> Result<bool> {
        let connection = lock(&self.reader);
        let sql = format!("SELECT EXISTS (SELECT 1 FROM online_albums l WHERE l.id = ?1 AND {BEYOND_SYNC})");
        Ok(connection.prepare_cached(&sql)?.query_row([album], |row| row.get(0))?)
    }

    /// The albums to read again: those read before that changed since, or were read too long before `now`.
    pub fn outdated_albums(&self, now: i64) -> Result<Vec<String>> {
        let connection = lock(&self.reader);
        let mut statement = connection.prepare_cached(&format!(
            "SELECT l.id FROM online_albums l
             WHERE l.read_at IS NOT NULL AND (l.is_stale = 1 OR l.read_at < ?1) AND {BEYOND_SYNC}"
        ))?;
        let ids = statement.query_map([now - READ_KEEPS], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// The asset with this `key`, which the user sees through an album alone.
    pub fn seen_asset(&self, key: i64) -> Result<Option<SeenAsset>> {
        if key < ENTRY_KEYS {
            return Ok(None);
        }
        let connection = lock(&self.reader);
        Ok(connection
            .prepare_cached(
                "SELECT album_id, asset_id, is_video, is_live, thumbhash FROM online_entries
                 WHERE number = ?1 AND in_library = 0",
            )?
            .query_row([key - ENTRY_KEYS], |row| {
                Ok(SeenAsset {
                    album: row.get(0)?,
                    id: row.get(1)?,
                    is_video: row.get(2)?,
                    is_live: row.get(3)?,
                    thumbhash: row.get(4)?,
                })
            })
            .optional()?)
    }

    /// The assets with these `keys` in the same order, those the user sees through an album alone among them. Whatever is
    /// gone, in the trash or hidden is left out.
    pub fn assets(&self, keys: &[i64]) -> Result<Vec<AssetRow>> {
        let sql = format!(
            "SELECT {COLUMNS}, 0, n.key FROM json_each(?1) n JOIN assets a ON a.key = n.value
             WHERE a.is_trashed = 0 AND a.visibility IN ('timeline', 'archive')
             UNION ALL
             SELECT {}, n.key FROM json_each(?1) n CROSS JOIN online_entries o ON o.number = n.value - {ENTRY_KEYS}
             WHERE o.is_listed = 1 AND o.is_shown = 1 AND o.in_library = 0
             ORDER BY 16",
            seen_columns()
        );
        let connection = lock(&self.reader);
        let mut statement = connection.prepare_cached(&sql)?;
        let rows = statement.query_map([serde_json::Value::from(keys).to_string()], |row| {
            let mut asset = asset_row(row)?;
            asset.flags |= row.get::<_, u32>(14)?;
            Ok(asset)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether an album shows the user an asset with this id that is not in their libraries.
    pub fn is_seen(&self, id: &str) -> Result<bool> {
        let connection = lock(&self.reader);
        Ok(connection
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM online_entries WHERE asset_id = ?1 AND in_library = 0)")?
            .query_row([id], |row| row.get(0))?)
    }

    pub fn has_asset(&self, id: &str) -> Result<bool> {
        self.is_there("SELECT EXISTS (SELECT 1 FROM assets WHERE id = ?1)", id)
    }

    /// Whether an asset came with an edit made elsewhere of the file with this id.
    pub fn has_untouched(&self, id: &str) -> Result<bool> {
        // By way of the file, as nothing finds an asset by `untouched_id` without going through all of them.
        self.is_there(
            "SELECT EXISTS (SELECT 1 FROM resources r JOIN assets a ON a.id = r.asset_id
                WHERE r.id = ?1 AND a.untouched_id = r.id)",
            id,
        )
    }

    /// Whether a face with this id is in an asset or, on Immich, a person has it.
    pub fn has_face(&self, id: &str) -> Result<bool> {
        self.is_there(
            "SELECT EXISTS (SELECT 1 FROM faces f JOIN assets a ON a.id = f.asset_id WHERE f.id = ?1)
                OR EXISTS (SELECT 1 FROM people WHERE id = ?1)",
            id,
        )
    }

    fn is_there(&self, sql: &str, id: &str) -> Result<bool> {
        Ok(lock(&self.reader).prepare_cached(sql)?.query_row([id], |row| row.get(0))?)
    }

    /// What the album says about the asset with this `key`; `None` when it says nothing.
    pub fn album_entry(&self, album: &str, key: i64) -> Result<Option<AlbumEntry>> {
        let connection = lock(&self.reader);
        let entry = |row: &rusqlite::Row<'_>| {
            let (width, height): (Option<u32>, Option<u32>) = (row.get(2)?, row.get(3)?);
            Ok(AlbumEntry {
                is_album_only: key >= ENTRY_KEYS,
                added_by: row.get(0)?,
                taken_at: row.get(1)?,
                size: width.zip(height),
            })
        };
        let columns = "o.added_by, CASE WHEN o.is_dated THEN o.taken_at END, o.width, o.height";
        let (condition, value) = if key < ENTRY_KEYS {
            ("o.asset_id = (SELECT id FROM assets WHERE key = ?2)", key)
        } else {
            ("o.number = ?2", key - ENTRY_KEYS)
        };
        Ok(connection
            .prepare_cached(&format!(
                "SELECT {columns} FROM online_entries o WHERE o.album_id = ?1 AND o.is_listed = 1 AND {condition}"
            ))?
            .query_row(params![album, value], entry)
            .optional()?)
    }
}

/// Whether the album is new or other than before. The list was asked for by the refresh of `epoch`.
fn put_album(transaction: &Transaction<'_>, album: &Album, user: &str, epoch: i64) -> rusqlite::Result<bool> {
    const TOLD: [&str; 13] = [
        "name",
        "created_at",
        "role",
        "owner",
        "members",
        "is_smart",
        "lacks_criteria",
        "count",
        "newest_at",
        "cover_asset_id",
        "cover_thumbhash",
        "is_cover_in_library",
        "is_cover_chosen",
    ];
    // While the album is not read, `Store::complete` counts what the user sends, of which an older list may not know.
    const COUNT: &str = "IIF(read_at IS NULL
        AND EXISTS (
            SELECT 1 FROM sent_to_albums s WHERE s.album_id = excluded.id AND IFNULL(s.seq > ?16, s.epoch > ?15)),
        count, excluded.count)";
    let columns = TOLD.join(", ");
    let sent = TOLD.map(|column| if column == "count" { COUNT.to_owned() } else { format!("excluded.{column}") });
    let sent = sent.join(", ");
    let role = match album.role {
        _ if album.owner.id.to_string() == user => "owner",
        AlbumRole::Owner => "owner",
        AlbumRole::Contributor => "contributor",
        AlbumRole::Viewer => "viewer",
    };
    let put = transaction
        .prepare_cached(&format!(
            "INSERT INTO online_albums (id, {columns})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT (id) DO UPDATE SET ({columns}, is_stale) = ({sent}, 1) WHERE ({columns}) IS NOT ({sent})"
        ))?
        .execute(params![
            album.id.to_string(),
            album.name,
            album.created_at.unix_timestamp(),
            role,
            album.owner.name,
            album.member_count,
            album.smart,
            album.criteria_gone,
            album.asset_count,
            album.newest_local.map(|local| local.assume_utc().unix_timestamp()),
            album.cover_asset_id.map(|id| id.to_string()),
            album.cover_thumbhash,
            album.cover_in_library,
            album.cover_chosen,
            epoch,
            album.as_of,
        ])?;
    Ok(put > 0)
}

/// To be called once the sync brought everything up to `seq`: what the list counts beyond the assets known here is what
/// others have in the albums. That stays so whatever becomes of the user's own, until the next list. Says whether the
/// sync had outrun the list, which then cannot have told of what the user did in between. An older server does not say
/// how far the sync came.
pub(super) fn count_others(transaction: &Transaction<'_>, seq: Option<i64>) -> rusqlite::Result<bool> {
    let Some(seq) = seq else { return Ok(false) };
    // The list is asked for before the sync, so the server went back to a backup. Its next list is to count again.
    transaction
        .execute("UPDATE online_albums SET as_of = NULL, others = NULL, others_as_of = NULL WHERE as_of > ?1", [seq])?;
    transaction.execute("UPDATE sent_to_albums SET seq = NULL WHERE seq > ?1", [seq])?;
    let albums: Vec<(String, i64)> = transaction
        .prepare_cached(&format!(
            "SELECT id, as_of FROM online_albums l
             WHERE as_of IS NOT NULL AND others_as_of IS NOT as_of AND read_at IS NULL AND {BEYOND_SYNC}"
        ))?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (album, _) in &albums {
        transaction
            .prepare_cached("UPDATE online_albums SET others = count - ?2, others_as_of = as_of WHERE id = ?1")?
            .execute(params![album, albums::counted(transaction, album)?])?;
    }
    Ok(albums.iter().any(|(_, as_of)| *as_of < seq))
}

/// Gives the covers a key that are seen through their album alone and that were not read with it.
fn keep_covers(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    let covers: Vec<(String, String, Option<String>)> = transaction
        .prepare_cached(
            "SELECT id, cover_asset_id, cover_thumbhash FROM online_albums
             WHERE cover_asset_id IS NOT NULL AND is_cover_in_library = 0",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut put = transaction.prepare_cached(
        "INSERT INTO online_entries (album_id, asset_id, is_listed, in_library, thumbhash, color)
         VALUES (?1, ?2, 0, 0, ?3, ?4)
         ON CONFLICT (album_id, asset_id) DO UPDATE SET thumbhash = excluded.thumbhash, color = excluded.color",
    )?;
    for (album, asset, thumbhash) in covers {
        put.execute(params![album, asset, thumbhash, average_color(thumbhash.as_deref())])?;
    }
    Ok(())
}

/// The id of what `item` is about, and whether the entry is new or other than before.
fn put_entry(
    transaction: &Transaction<'_>,
    album: &str,
    item: &AlbumItem,
    user: &str,
    taken_at: i64,
    is_dated: bool,
) -> rusqlite::Result<(String, bool)> {
    const TOLD: [&str; 14] = [
        "is_listed",
        "in_library",
        "added_by",
        "can_remove",
        "can_save",
        "is_video",
        "is_live",
        "taken_at",
        "is_dated",
        "width",
        "height",
        "duration_ms",
        "thumbhash",
        "color",
    ];
    let columns = TOLD.join(", ");
    let sent = TOLD.map(|column| format!("excluded.{column}")).join(", ");
    let (id, seen) = match &item.asset {
        AlbumAsset::Library(asset) => (asset.id, None),
        AlbumAsset::Album(shared) => (shared.picture.id, Some(shared)),
    };
    let id = id.to_string();
    let picture = seen.map(|shared| &shared.picture);
    let thumbhash = picture.and_then(|picture| picture.thumbhash.as_deref());
    let put = transaction
        .prepare_cached(&format!(
            "INSERT INTO online_entries (album_id, asset_id, {columns})
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT (album_id, asset_id) DO UPDATE SET ({columns}) = ({sent}) WHERE ({columns}) IS NOT ({sent})"
        ))?
        .execute(params![
            album,
            id,
            seen.is_none(),
            (item.added_by.id.to_string() != user).then_some(&item.added_by.name),
            item.can_remove,
            seen.is_none_or(|shared| shared.can_download),
            picture.is_some_and(|picture| picture.kind == AssetKind::Video),
            picture.is_some_and(|picture| picture.live_photo),
            taken_at,
            is_dated,
            picture.and_then(|picture| picture.width),
            picture.and_then(|picture| picture.height),
            picture.and_then(|picture| picture.duration_ms).and_then(|duration| i64::try_from(duration).ok()),
            thumbhash,
            average_color(thumbhash),
        ])?;
    Ok((id, put > 0))
}

/// The key of the asset `id` as the user sees it through `album`; `None` when they do not.
pub(super) fn seen_key(connection: &Connection, album: &str, id: &str) -> rusqlite::Result<Option<i64>> {
    connection
        .prepare_cached(
            "SELECT number FROM online_entries WHERE album_id = ?1 AND asset_id = ?2 AND in_library = 0 AND is_shown = 1",
        )?
        .query_row([album, id], |row| row.get::<_, i64>(0))
        .optional()
        .map(|number| number.map(|number| number + ENTRY_KEYS))
}

#[cfg(test)]
mod tests {
    use elea_protocol::Collection;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::changes::{AlbumUndo, Change};
    use crate::error::Error;
    use crate::model::{AlbumOrder, AlbumRole, AlbumSummary, LibraryFilter, Scope};
    use crate::store::mirror::tests::Household;

    /// An album of Ben's that he shares with Anna.
    struct Shared {
        home: Household,
        id: Uuid,
        /// As the list of albums tells it.
        told: Value,
    }

    impl Shared {
        fn new() -> Self {
            let (home, id) = (Household::new(), Uuid::now_v7());
            let told = json!({
                "id": id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z", "assetCount": 0, "coverAssetId": null,
                "coverThumbhash": null, "coverInLibrary": false, "coverChosen": false,
                "owner": { "id": home.ben, "name": "Ben" }, "role": "viewer", "memberCount": 1, "smart": false,
                "criteriaGone": false, "newestLocal": null,
            });
            Self { home, id, told }
        }

        /// The list tells `changes` of it, and nothing of any other album.
        fn list(&mut self, changes: &Value) -> Kept {
            for (name, value) in changes.as_object().expect("fields") {
                self.told[name] = value.clone();
            }
            keep(&self.home, &[&self.told])
        }

        /// The sync brings everything up to `seq`, and of the user's own album also what is in it now or no longer.
        fn sync(&self, seq: i64, entries: &[(Uuid, bool)]) -> bool {
            let entries = if self.told["role"] == "owner" { entries } else { &[] };
            let (held, gone): (Vec<_>, Vec<_>) = entries.iter().partition(|(_, holds)| *holds);
            let held: Vec<Value> = held
                .iter()
                .map(|(id, _)| json!({ "albumId": self.id, "assetId": id, "addedAt": "2026-12-20T10:00:00Z" }))
                .collect();
            let gone: Vec<Value> =
                gone.iter().map(|(id, _)| json!({ "kind": "albumAsset", "albumId": self.id, "assetId": id })).collect();
            let rows = json!({ "seq": seq, "albumAssets": held, "tombstones": gone });
            self.home.sync_since(self.home.store.begin_refresh(), &rows)
        }

        fn begin(&self) -> Reading {
            self.home.store.begin_reading(&self.id.to_string()).expect("begin").expect("beyond the sync")
        }

        /// The album is read, and holds these.
        fn read(&self, items: &[Value]) -> Kept {
            read(&self.home, self.id, items)
        }

        fn rows(&self) -> Vec<AssetRow> {
            rows(&self.home, self.id)
        }

        fn keys(&self) -> Vec<i64> {
            self.rows().into_iter().map(|row| row.key).collect()
        }

        fn summary(&self) -> AlbumSummary {
            summary(&self.home, self.id)
        }

        /// What somebody else shows Anna, taken at noon of `day` in May.
        fn seen(&self, id: Uuid, day: Option<u32>) -> Value {
            self.item(
                &json!({
                    "source": "album", "canDownload": false,
                    "picture": {
                        "id": id, "kind": "image", "capturedLocal": day.map(|day| format!("2026-05-{day:02}T12:00:00.000000000")),
                        "width": 4, "height": 3, "durationMs": null, "livePhoto": false, "thumbhash": null,
                    },
                }),
                self.home.ben,
            )
        }

        /// What Anna has in a library herself.
        fn own(&self, id: Uuid) -> Value {
            let mut asset = self.home.asset(id, false, self.home.anna);
            asset["source"] = json!("library");
            self.item(&asset, self.home.anna)
        }

        fn item(&self, asset: &Value, added_by: Uuid) -> Value {
            let name = if added_by == self.home.ben { "Ben" } else { "Anna" };
            json!({
                "asset": asset, "addedBy": { "id": added_by, "name": name }, "canRemove": added_by == self.home.anna,
            })
        }

        /// One of Anna's own that is in the trash, as the server sends it.
        fn trashed(&self, id: Uuid) -> Value {
            let mut asset = self.home.asset(id, false, self.home.anna);
            asset["trashedAt"] = json!("2026-12-20T10:00:00Z");
            asset["trashedBy"] = json!(self.home.anna);
            asset
        }

        /// A photo of Anna's own library taken at noon of `day` in May.
        fn add(&self, day: u32) -> (Uuid, i64) {
            let id = Uuid::now_v7();
            let mut asset = self.home.asset(id, false, self.home.anna);
            asset["capture"] = json!({ "local": format!("2026-05-{day:02}T12:00:00.000000000"), "offsetSeconds": null, "source": "offset" });
            self.home.sync(&json!({ "assets": [asset] }));
            (id, self.home.key(id))
        }

        fn queue(&self, holds: bool, ids: &[Uuid]) {
            let (album, ids) = (self.id.to_string(), ids.iter().map(Uuid::to_string).collect());
            let change = if holds { Change::AddToAlbum { album, ids } } else { Change::RemoveFromAlbum { album, ids } };
            self.home.store.enqueue(&[change]).expect("enqueue");
        }

        fn change(&self, adds: bool, keys: &[i64]) -> Vec<AlbumUndo> {
            self.home.store.enqueue_in_album(&self.id.to_string(), keys, adds, 1000).expect("change")
        }

        fn undo(&self, undo: Vec<AlbumUndo>) {
            let undo: Vec<Change> = undo.into_iter().map(Change::UndoInAlbum).collect();
            self.home.store.enqueue(&undo).expect("undo");
        }
    }

    fn keep(home: &Household, told: &[&Value]) -> Kept {
        keep_since(home, home.store.begin_refresh(), told)
    }

    /// The list comes with the refresh of `epoch`.
    fn keep_since(home: &Household, epoch: i64, told: &[&Value]) -> Kept {
        let albums: Vec<Album> = serde_json::from_value(json!(told)).expect("albums");
        home.store.keep_albums(&albums, &home.anna.to_string(), epoch).expect("keep")
    }

    fn read(home: &Household, album: Uuid, items: &[Value]) -> Kept {
        let items: Vec<AlbumItem> = serde_json::from_value(json!(items)).expect("items");
        let reading = home.store.begin_reading(&album.to_string()).expect("begin").expect("beyond the sync");
        let (user, mut seen) = (home.anna.to_string(), Vec::new());
        let page =
            home.store.keep_entries(&reading, &items, &user, &mut seen, &mut None).expect("keep").expect("counts");
        let whole = home.store.keep_read(&reading, &seen, 1).expect("read").expect("counts");
        Kept { changed: page.changed || whole.changed, removed: whole.removed }
    }

    fn rows(home: &Household, album: Uuid) -> Vec<AssetRow> {
        home.store.timeline(&Scope::Album(album.to_string()), LibraryFilter::All, 0).expect("album")
    }

    fn summary(home: &Household, album: Uuid) -> AlbumSummary {
        let albums = home.store.albums().expect("albums");
        albums.into_iter().find(|summary| summary.id == album.to_string()).expect("the album")
    }

    const NOT_CHANGED: Kept = Kept { changed: false, removed: false };

    #[test]
    fn lists_what_others_share_and_what_fills_itself() {
        let mut album = Shared::new();
        let kept = album.list(&json!({ "assetCount": 7, "newestLocal": "2026-05-03T12:00:00.000000000" }));
        assert_eq!(kept, Kept { changed: true, removed: false });
        assert_eq!(album.list(&json!({})), NOT_CHANGED);

        let shared = album.summary();
        assert_eq!(
            (shared.name.as_str(), shared.owner.as_deref(), shared.role),
            ("Lake", Some("Ben"), AlbumRole::Viewer)
        );
        assert_eq!((shared.count, shared.start, shared.end), (7, None, Some(1_777_809_600)));
        assert!(shared.shared && !shared.is_smart && !shared.is_read);

        let owner = json!({ "id": album.home.anna, "name": "Anna" });
        album.list(&json!({ "owner": owner, "role": "owner", "memberCount": 0, "smart": true, "criteriaGone": true }));
        let smart = album.summary();
        assert_eq!((smart.owner, smart.role, smart.shared), (None, AlbumRole::Owner, false));
        assert!(smart.is_smart && smart.lacks_criteria);

        assert_eq!(keep(&album.home, &[]), Kept { changed: true, removed: true });
        assert_eq!(album.home.store.albums().expect("albums"), []);
    }

    #[test]
    fn an_own_album_the_server_buried_does_not_come_back_with_an_older_list() {
        let mut album = Shared::new();
        album
            .home
            .sync(&json!({ "albums": [{ "id": album.id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z" }] }));
        album.list(&json!({ "owner": { "id": album.home.anna, "name": "Anna" }, "role": "owner" }));
        assert!(album.summary().shared);
        assert_eq!(album.summary().members, 1);

        album.home.sync(&json!({ "tombstones": [{ "kind": "album", "id": album.id }] }));

        assert_eq!(album.home.store.albums().expect("albums"), []);
    }

    #[test]
    fn shows_what_others_added_among_the_users_own_and_nowhere_else() {
        let mut album = Shared::new();
        let (own, own_key) = album.add(2);
        let [first, undated, last] = std::array::from_fn(|_| Uuid::now_v7());
        album.list(&json!({ "assetCount": 4 }));
        let items = [
            album.seen(first, Some(1)),
            album.own(own),
            album.seen(last, Some(3)),
            // The server lists it last; here it stays beside the one before.
            album.seen(undated, None),
        ];
        assert_eq!(album.read(&items), Kept { changed: true, removed: false });
        assert_eq!(album.read(&items), NOT_CHANGED);

        let shown = album.rows();
        let is_foreign = |row: &AssetRow| row.flags & flags::ALBUM_ONLY != 0;
        assert_eq!(shown.iter().map(is_foreign).collect::<Vec<_>>(), [true, false, true, true]);
        assert_eq!(shown[1].key, own_key);
        let days: Vec<i64> = shown.iter().map(|row| (row.local_time - 1_777_636_800) / 86400).collect();
        assert_eq!(days, [0, 1, 2, 2]);
        let summary = album.summary();
        assert_eq!((summary.count, summary.is_read), (4, true));
        assert_eq!((summary.start, summary.end), (Some(1_777_636_800), Some(1_777_809_600)));

        let store = &album.home.store;
        for scope in [
            Scope::Library,
            Scope::Favorites,
            Scope::Collection(Collection::RecentlyAdded),
            Scope::Trash,
            Scope::Archive,
        ] {
            let keys = store.timeline(&scope, LibraryFilter::All, 0).expect("timeline");
            assert!(keys.iter().all(|row| row.key == own_key), "{scope:?}");
        }
        store.set_search_results("lake", &[first.to_string(), own.to_string()], 0).expect("search");
        let found = store.timeline(&Scope::Search("lake".to_owned()), LibraryFilter::All, 0).expect("found");
        assert_eq!(found.iter().map(|row| row.key).collect::<Vec<_>>(), [own_key]);
        let foreign = shown[0].key;
        assert_eq!(store.asset_id(foreign).expect("id"), None, "no way to the original");
        assert_eq!(store.asset_ids(&[foreign, own_key]).expect("ids"), [own.to_string()], "no change of it either");
        assert_eq!(store.photo_source(foreign).expect("source"), None);
    }

    #[test]
    fn says_what_the_user_may_do_with_each() {
        let mut album = Shared::new();
        let (own, _) = album.add(1);
        let mut savable = album.seen(Uuid::now_v7(), Some(2));
        savable["asset"]["canDownload"] = json!(true);
        let items = [album.own(own), savable, album.seen(Uuid::now_v7(), Some(3))];
        album.list(&json!({}));
        album.read(&items);
        let may = |album: &Shared| -> Vec<(bool, bool)> {
            let has = |row: &AssetRow, flag| row.flags & flag != 0;
            album.rows().iter().map(|row| (has(row, flags::REMOVABLE), has(row, flags::SAVABLE))).collect()
        };
        assert_eq!(may(&album), [(true, true), (false, true), (false, false)]);

        let anna = json!({ "id": album.home.anna, "name": "Anna" });
        album.list(&json!({ "owner": anna, "role": "owner", "smart": true }));
        assert_eq!(may(&album)[0], (false, true), "a smart album fills itself");
    }

    #[test]
    fn tells_who_added_what() {
        let mut album = Shared::new();
        let (own, own_key) = album.add(1);
        album.list(&json!({}));
        album.read(&[album.own(own), album.seen(Uuid::now_v7(), Some(2)), album.seen(Uuid::now_v7(), None)]);
        let entry = |key| album.home.store.album_entry(&album.id.to_string(), key).expect("entry");

        let keys = album.keys();
        let own = entry(own_key).expect("own");
        assert_eq!((own.added_by, own.is_album_only), (None, false));
        let seen = AlbumEntry {
            is_album_only: true,
            added_by: Some("Ben".to_owned()),
            taken_at: Some(1_777_723_200),
            size: Some((4, 3)),
        };
        assert_eq!(entry(keys[1]), Some(seen));
        assert_eq!(entry(keys[2]).expect("undated").taken_at, None);
        assert_eq!(entry(own_key + 100), None);
        assert_eq!(album.home.store.album_entry(&Uuid::now_v7().to_string(), keys[1]).expect("entry"), None);
    }

    #[test]
    fn an_asset_that_comes_into_a_library_of_the_user_shows_once() {
        let mut album = Shared::new();
        let id = Uuid::now_v7();
        album.list(&json!({}));
        album.read(&[album.seen(id, Some(1))]);
        assert!(album.keys()[0] >= ENTRY_KEYS);

        album.home.sync(&json!({ "assets": [album.home.asset(id, false, album.home.anna)] }));
        assert_eq!(album.keys(), [album.home.key(id)], "before the server says so of the album");
        album.read(&[album.own(id)]);
        assert_eq!(album.keys(), [album.home.key(id)]);
        assert_eq!(album.summary().count, 1);
    }

    #[test]
    fn what_ends_is_forgotten_and_its_key_never_used_again() {
        let mut album = Shared::new();
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        album.list(&json!({}));
        album.read(&[album.seen(first, Some(1)), album.seen(second, Some(2))]);
        let before = album.keys();
        let store = &album.home.store;
        assert_eq!(store.seen_asset(before[0]).expect("seen").map(|seen| seen.id), Some(first.to_string()));

        assert_eq!(album.read(&[album.seen(second, Some(2))]), Kept { changed: true, removed: true });
        assert_eq!(album.keys(), before[1..]);
        assert_eq!(store.seen_asset(before[0]).expect("seen"), None);
        assert!(!store.is_seen(&first.to_string()).expect("seen"));

        let gone = store.forget_album(&album.id.to_string()).expect("forget");
        assert_eq!(gone, Kept { changed: true, removed: true });
        assert_eq!(store.seen_asset(before[1]).expect("seen"), None);
        assert_eq!(album.keys(), [0; 0]);

        album.list(&json!({}));
        album.read(&[album.seen(first, Some(1))]);
        assert!(album.keys()[0] > before[1]);
    }

    #[test]
    fn nothing_is_kept_of_an_album_that_ended_while_it_was_read() {
        let mut album = Shared::new();
        album.list(&json!({}));
        let reading = album.begin();
        keep(&album.home, &[]);
        assert!(!keeps(&album, &reading, &[album.seen(Uuid::now_v7(), Some(1))]));
        assert_eq!(album.keys(), [0; 0]);
        assert!(album.home.store.begin_reading(&album.id.to_string()).expect("begin").is_none());
    }

    #[test]
    fn what_others_added_goes_once_the_user_shares_their_album_no_longer() {
        let mut album = Shared::new();
        let anna = json!({ "id": album.home.anna, "name": "Anna" });
        let (own, own_key) = album.add(1);
        let seen = Uuid::now_v7();
        album.home.sync(&json!({
            "albums": [{ "id": album.id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z" }],
            "albumAssets": [{ "albumId": album.id, "assetId": own, "addedAt": "2026-12-20T10:00:00Z" }],
        }));
        album.list(&json!({ "owner": anna, "role": "owner", "assetCount": 2 }));
        assert_eq!(album.summary().count, 2);
        album.read(&[album.own(own), album.seen(seen, Some(2))]);
        assert_eq!(album.keys().len(), 2);
        assert_eq!(album.summary().count, 2);

        assert_eq!(album.list(&json!({ "memberCount": 0, "assetCount": 1 })), Kept { changed: true, removed: true });

        assert_eq!(album.keys(), [own_key]);
        assert!(!album.home.store.is_seen(&seen.to_string()).expect("seen"));
        assert!(album.home.store.begin_reading(&album.id.to_string()).expect("begin").is_none());
    }

    #[test]
    fn a_resync_leaves_albums_of_others_as_they_are() {
        let mut album = Shared::new();
        let (own, own_key) = album.add(1);
        album.list(&json!({ "role": "contributor" }));
        album.read(&[album.own(own), album.seen(Uuid::now_v7(), Some(2))]);
        let before = album.keys();

        album.home.store.begin_resync().expect("resync");
        album.home.sync(&json!({ "assets": [album.home.asset(own, false, album.home.anna)] }));

        assert_eq!(before, [own_key, before[1]]);
        assert_eq!(album.keys().len(), 2);
    }

    #[test]
    fn what_the_user_adds_shows_once_before_and_after_the_server_has_it() {
        let mut album = Shared::new();
        let ((own, own_key), seen) = (album.add(1), Uuid::now_v7());
        album.list(&json!({ "role": "contributor", "assetCount": 1 }));
        album.queue(true, &[own]);
        assert_eq!((album.keys(), album.summary().count), (vec![own_key], 2), "in an album nobody opened");

        // Read while the change is on its way, once before the server had it and once after.
        album.read(&[album.seen(seen, Some(2))]);
        assert_eq!((album.keys().len(), album.summary().count), (2, 2));
        album.read(&[album.own(own), album.seen(seen, Some(2))]);
        assert_eq!((album.keys().len(), album.summary().count), (2, 2));

        album.home.send();
        assert_eq!((album.keys().len(), album.summary().count), (2, 2));
        album.home.sync(&json!({}));
        assert_eq!((album.keys().len(), album.summary().count), (2, 2), "the change is let go of");

        album.queue(false, &[own]);
        assert_eq!((album.keys().len(), album.summary().count), (1, 1));
        album.home.send();
        album.home.sync(&json!({}));
        assert_eq!((album.keys().len(), album.summary().count), (1, 1));

        album.queue(true, &[own]);
        assert_eq!(album.keys()[0], own_key);
        album.home.refuse();
        assert_eq!(album.keys().len(), 1);
        assert_ne!(album.keys()[0], own_key);
    }

    #[test]
    fn an_album_nobody_opened_counts_what_was_sent_before_the_list_does() {
        // The sync brings what is in the second one, except for what others added.
        for role in ["contributor", "owner"] {
            let mut album = Shared::new();
            let ((had, _), (new, _)) = (album.add(1), album.add(2));
            if role == "owner" {
                let entry = json!({ "albumId": album.id, "assetId": had, "addedAt": "2026-12-01T10:00:00Z" });
                album.home.sync(&json!({
                    "albums": [{ "id": album.id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z" }],
                    "albumAssets": [entry],
                }));
                album.told["owner"] = json!({ "id": album.home.anna, "name": "Anna" });
            }
            album.list(&json!({ "role": role, "assetCount": 5 }));
            assert_eq!(album.summary().count, 5, "{role}");

            for (holds, count) in [(true, 6), (false, 5), (true, 6)] {
                album.queue(holds, &[new]);
                assert_eq!(album.summary().count, count, "{role}, queued: {holds}");
                album.home.send();
                assert_eq!(album.summary().count, count, "{role}, sent: {holds}");
            }
            album.home.sync(&json!({}));
            assert_eq!(album.summary().count, 6, "{role}: a sync without the list");
            album.list(&json!({ "assetCount": 6 }));
            assert_eq!(album.summary().count, 6, "{role}: the list knows of it");
        }
    }

    #[test]
    fn an_older_list_does_not_take_back_the_count_of_what_was_sent_since() {
        for knows in [false, true] {
            let mut album = Shared::new();
            let (own, _) = album.add(1);
            album.list(&json!({ "role": "contributor", "assetCount": 5 }));
            let older = album.home.store.begin_refresh();
            album.queue(true, &[own]);
            album.home.send();

            album.told["assetCount"] = json!(if knows { 6 } else { 5 });
            keep_since(&album.home, older, &[&album.told]);
            assert_eq!(album.summary().count, 6, "asked for before, answered after: {knows}");

            album.list(&json!({ "assetCount": 9 }));
            assert_eq!(album.summary().count, 9, "the next one counts");
        }
    }

    /// Albums with five photos of others and one of Anna's, as of 10. The sync brings hers in the second one alone.
    fn counted_as_of_ten() -> [(Shared, Uuid); 2] {
        ["contributor", "owner"].map(|role| {
            let mut album = Shared::new();
            let (had, _) = album.add(1);
            album.told["role"] = json!(role);
            if role == "owner" {
                album.told["owner"] = json!({ "id": album.home.anna, "name": "Anna" });
                let made = json!({ "id": album.id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z" });
                album.home.sync(&json!({ "albums": [made] }));
            }
            album.list(&json!({ "asOf": 9, "assetCount": 5 }));
            album.sync(9, &[]);
            album.queue(true, &[had]);
            album.home.send_as(Some(10));
            album.list(&json!({ "asOf": 10, "assetCount": 6 }));
            album.sync(10, &[(had, true)]);
            assert_eq!(album.summary().count, 6, "{role}");
            (album, had)
        })
    }

    #[test]
    fn a_change_the_list_knows_of_before_it_is_answered_counts_once() {
        for syncs_first in [false, true] {
            for (mut album, had) in counted_as_of_ten() {
                let role = album.told["role"].clone();
                let (new, _) = album.add(2);
                for (seq, holds, id, count) in [(11, true, new, 7), (12, false, had, 6), (13, false, new, 5)] {
                    album.queue(holds, &[id]);
                    album.list(&json!({ "asOf": seq, "assetCount": count }));
                    assert_eq!(album.summary().count, count, "{role}, {seq}: before the answer");
                    if syncs_first {
                        album.sync(seq, &[(id, holds)]);
                    }
                    album.home.send_as(Some(seq));
                    assert_eq!(album.summary().count, count, "{role}, {seq}: answered");
                    if !syncs_first {
                        album.sync(seq, &[(id, holds)]);
                    }
                    assert_eq!(album.summary().count, count, "{role}, {seq}: synced");
                }
            }
        }
    }

    #[test]
    fn taking_out_the_last_one_leaves_nothing_whenever_it_is_answered() {
        let mut album = Shared::new();
        let (own, _) = album.add(1);
        album.queue(true, &[own]);
        album.list(&json!({ "role": "contributor", "asOf": 10, "assetCount": 0 }));
        album.home.send_as(Some(11));
        album.queue(false, &[own]);

        album.list(&json!({ "asOf": 12, "assetCount": 0 }));
        album.sync(12, &[]);
        assert_eq!(album.summary().count, 0);
        album.home.send_as(Some(12));

        assert_eq!(album.summary().count, 0);
    }

    #[test]
    fn a_trashed_photo_is_not_made_up_for_by_those_of_others() {
        for (mut album, had) in counted_as_of_ten() {
            let role = album.told["role"].clone();
            album.home.store.enqueue(&[Change::Trash { ids: vec![had.to_string()] }]).expect("trash");
            assert_eq!(album.summary().count, 5, "{role}: queued");
            album.home.send_as(Some(11));
            album.home.sync(&json!({ "seq": 11, "assets": [album.trashed(had)] }));
            assert_eq!(album.summary().count, 5, "{role}: synced, and the list did not come");
            assert!(!album.sync(13, &[]), "{role}: counted once");
            assert_eq!(album.summary().count, 5, "{role}: and synced again");

            album.list(&json!({ "asOf": 12, "assetCount": 8 }));
            album.sync(12, &[]);
            assert_eq!(album.summary().count, 8, "{role}: others added three");
        }
    }

    #[test]
    fn a_sync_that_outran_the_list_says_so_and_the_next_list_counts() {
        for (mut album, had) in counted_as_of_ten() {
            let role = album.told["role"].clone();
            album.list(&json!({ "asOf": 11, "assetCount": 7 }));
            let rows = json!({ "seq": 13, "assets": [album.trashed(had)] });
            assert!(album.home.sync_since(album.home.store.begin_refresh(), &rows), "{role}");
            assert!(!album.sync(14, &[]), "{role}: the list was counted once");

            album.list(&json!({ "asOf": 14, "assetCount": 6 }));
            assert!(!album.sync(14, &[]), "{role}");
            assert_eq!(album.summary().count, 6, "{role}");
        }
    }

    #[test]
    fn a_list_that_comes_before_the_sync_does_not_count_a_trashed_photo_off_twice() {
        for (mut album, had) in counted_as_of_ten() {
            album.home.store.enqueue(&[Change::Trash { ids: vec![had.to_string()] }]).expect("trash");
            album.home.send_as(Some(11));
            album.list(&json!({ "asOf": 11, "assetCount": 5 }));
            assert_eq!(album.summary().count, 5, "{}", album.told["role"]);
        }
    }

    #[test]
    fn a_list_from_before_the_one_that_is_kept_changes_nothing() {
        for (mut album, _) in counted_as_of_ten() {
            let before = album.summary();
            assert_eq!(album.list(&json!({ "asOf": 9, "name": "Sea", "assetCount": 2 })), NOT_CHANGED);
            assert_eq!(album.summary(), before);
            let mut other = album.told.clone();
            other["id"] = json!(Uuid::now_v7());
            assert_eq!(keep(&album.home, &[&other]), NOT_CHANGED);
            assert_eq!(album.summary(), before, "nor does it take away what it does not know");
        }
    }

    #[test]
    fn a_change_that_waited_for_the_network_counts_on_top_of_the_list_before_it() {
        for (mut album, _) in counted_as_of_ten() {
            let role = album.told["role"].clone();
            let (new, _) = album.add(2);
            album.queue(true, &[new]);
            album.list(&json!({ "asOf": 12, "assetCount": 9 }));
            album.sync(12, &[]);
            assert_eq!(album.summary().count, 10, "{role}: waiting");

            album.home.send_as(Some(13));
            assert_eq!(album.summary().count, 10, "{role}: sent");
            album.sync(13, &[(new, true)]);
            assert_eq!(album.summary().count, 10, "{role}: synced");

            album.list(&json!({ "asOf": 13, "assetCount": 10 }));
            assert_eq!(album.summary().count, 10, "{role}: listed");
            album.sync(13, &[]);
            assert_eq!(album.summary().count, 10, "{role}: both");
        }
    }

    #[test]
    fn a_list_asked_for_before_a_change_counts_if_it_was_told_after_it() {
        for (as_of, count) in [(11, 8), (12, 9)] {
            for (mut album, _) in counted_as_of_ten() {
                let (new, _) = album.add(2);
                let earlier = album.home.store.begin_refresh();
                album.queue(true, &[new]);
                album.home.send_as(Some(12));
                album.told["asOf"] = json!(as_of);
                album.told["assetCount"] = json!(count);
                keep_since(&album.home, earlier, &[&album.told]);
                album.sync(12, &[(new, true)]);
                let expected = if as_of < 12 { 7 } else { 9 };
                assert_eq!(album.summary().count, expected, "{}, as of {as_of}", album.told["role"]);
            }
        }
    }

    #[test]
    fn without_a_number_from_the_server_counts_as_before_there_was_one() {
        // A command an older server did, sent again.
        for (mut album, _) in counted_as_of_ten() {
            let (new, _) = album.add(2);
            album.queue(true, &[new]);
            album.home.send_as(None);
            assert_eq!(album.summary().count, 7);
            album.list(&json!({ "asOf": 12, "assetCount": 7 }));
            assert_eq!(album.summary().count, 7);
            album.sync(12, &[(new, true)]);
            assert_eq!(album.summary().count, 7);
        }
        // An older server, also one that was brought back to an older version.
        for (mut album, had) in counted_as_of_ten() {
            album.told["asOf"] = Value::Null;
            album.list(&json!({ "assetCount": 8 }));
            assert_eq!(album.summary().count, 8);
            album.home.sync(&json!({}));
            assert_eq!(album.summary().count, 8);
            album.queue(false, &[had]);
            assert_eq!(album.summary().count, 7);
            album.home.send_as(None);
            assert_eq!(album.summary().count, 7);
            album.list(&json!({ "assetCount": 7 }));
            assert_eq!(album.summary().count, 7);
        }
    }

    #[test]
    fn a_server_that_went_back_to_a_backup_is_listened_to_again() {
        for (mut album, _) in counted_as_of_ten() {
            let role = album.told["role"].clone();
            assert_eq!(album.list(&json!({ "asOf": 4, "assetCount": 3 })), NOT_CHANGED);
            album.sync(4, &[]);

            album.list(&json!({ "asOf": 5, "assetCount": 3 }));
            album.sync(5, &[]);
            assert_eq!(album.summary().count, 3, "{role}");
        }
    }

    #[test]
    fn an_album_shared_once_more_counts_anew() {
        let [_, (mut album, _)] = counted_as_of_ten();
        album.list(&json!({ "asOf": 11, "assetCount": 1, "memberCount": 0 }));
        album.sync(11, &[]);
        assert_eq!(album.summary().count, 1);
        album.list(&json!({ "asOf": 12, "assetCount": 3, "memberCount": 1 }));
        assert_eq!(album.summary().count, 3);
    }

    #[test]
    fn an_undo_takes_back_only_what_the_change_did() {
        let mut album = Shared::new();
        let ((had, had_key), (new, new_key)) = (album.add(1), album.add(2));
        let seen = Uuid::now_v7();
        album.list(&json!({ "role": "contributor" }));
        album.read(&[album.own(had), album.seen(seen, Some(3))]);
        let before = album.keys();

        let undo = album.change(true, &[had_key, new_key, -1]);
        assert_eq!(undo.iter().map(|part| part.ids.clone()).collect::<Vec<_>>(), [vec![new.to_string()]]);
        assert_eq!(album.keys().len(), 3);
        assert_eq!(album.change(true, &[had_key, new_key]), []);

        // While neither reached the server, then once it has the first.
        for sent in [false, true] {
            album.undo(undo.clone());
            assert_eq!(album.keys(), before, "sent: {sent}");
            if sent {
                album.home.send();
                album.home.sync(&json!({}));
                assert_eq!(album.keys(), before);
            } else {
                album.home.send();
                album.home.refuse();
                assert_eq!(album.keys().len(), 3, "the server knows of no such change any more");
            }
        }

        // What only the album shows the user comes back as well.
        let undo = album.change(false, &before);
        assert_eq!((undo.iter().map(|part| part.ids.len()).sum::<usize>(), album.keys()), (2, vec![]));
        album.home.send();
        album.undo(undo);
        album.home.send();
        assert_eq!(album.keys(), before);
    }

    #[test]
    fn a_refused_change_takes_its_undo_along() {
        let mut album = Shared::new();
        let (_, key) = album.add(1);
        album.list(&json!({ "role": "contributor" }));
        album.read(&[]);
        let undo = album.change(true, &[key]);
        album.undo(undo);
        assert_eq!(album.home.store.pending_changes().expect("queue"), 2);

        album.home.refuse();

        assert_eq!(album.home.store.pending_changes().expect("queue"), 0);
        assert_eq!(album.keys(), [0; 0]);
    }

    #[test]
    fn what_is_left_out_of_a_change_shows_as_the_server_has_it_with_its_undo_behind_it() {
        let mut album = Shared::new();
        let ((had, _), (gone, gone_key), (_, new_key)) = (album.add(1), album.add(2), album.add(3));
        let seen = Uuid::now_v7();
        album.list(&json!({ "role": "contributor" }));
        album.read(&[album.own(had), album.seen(seen, Some(4))]);
        let before = album.keys();
        let store = &album.home.store;
        let leave_out = |left: Uuid| {
            let (id, _) = store.next_change().expect("next").expect("queued");
            assert!(store.leave_out(id, &[left]).expect("leave out"));
        };

        for (left, shown) in [(seen, before[1]), (had, before[0])] {
            album.queue(false, &[had, seen]);
            assert_eq!(album.keys(), [0; 0]);
            leave_out(left);
            assert_eq!((album.keys(), album.summary().count), (vec![shown], 1));
            album.home.refuse();
            assert_eq!(album.keys(), before);
        }

        let undo = album.change(true, &[gone_key, new_key]);
        leave_out(gone);
        assert_eq!(album.keys(), [before[0], new_key, before[1]]);
        album.undo(undo);
        assert_eq!(album.keys(), before);
        album.home.send();
        album.home.send();
        assert_eq!((album.keys(), album.summary().count), (before, 2));
    }

    #[test]
    fn a_change_of_many_goes_in_parts_the_undo_takes_back_from_the_last() {
        let mut album = Shared::new();
        let added: Vec<(Uuid, i64)> = (1..=3).map(|day| album.add(day)).collect();
        album.list(&json!({ "role": "contributor" }));
        album.read(&[]);
        let keys: Vec<i64> = added.iter().map(|(_, key)| *key).collect();
        let undo = album.home.store.enqueue_in_album(&album.id.to_string(), &keys, true, 2).expect("add");
        let ids: Vec<Vec<String>> = undo.iter().map(|part| part.ids.clone()).collect();
        assert_eq!(ids, [vec![added[2].0.to_string()], vec![added[0].0.to_string(), added[1].0.to_string()]]);
        assert_eq!(album.keys(), keys);
        album.undo(undo);
        assert_eq!(album.keys(), [0; 0]);
    }

    #[test]
    fn a_sent_addition_stays_when_the_album_was_read_just_before() {
        let mut album = Shared::new();
        let (own, own_key) = album.add(1);
        album.list(&json!({ "role": "contributor" }));
        album.queue(true, &[own]);
        album.home.send();
        album.read(&[]);
        assert_eq!(album.keys(), [own_key]);
    }

    #[test]
    fn an_older_list_does_not_take_a_chosen_cover_back() {
        let mut album = Shared::new();
        let ((own, own_key), seen) = (album.add(1), Uuid::now_v7());
        let synced = json!({ "id": album.id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z" });
        let filed = json!({ "albumId": album.id, "assetId": own, "addedAt": "2026-12-02T10:00:00Z" });
        album.home.sync(&json!({ "albums": [synced], "albumAssets": [filed] }));
        let old = json!({ "role": "owner", "coverAssetId": own, "coverInLibrary": true, "coverChosen": true });
        album.list(&old);
        album.read(&[album.own(own), album.seen(seen, Some(2))]);
        let seen_key = album.keys()[1];
        let cover = |album: &Shared| (album.summary().cover, album.summary().is_cover_chosen);

        for (chosen, shown) in [(Some(seen_key), (Some(seen_key), true)), (None, (Some(own_key), false))] {
            let refresh = album.home.store.begin_refresh();
            album.home.store.enqueue_cover(&album.id.to_string(), chosen).expect("queued");
            album.home.send();
            keep_since(&album.home, refresh, &[&album.told]);
            assert_eq!(cover(&album), shown, "{chosen:?}");
            album.home.sync_since(refresh, &json!({}));
            assert_eq!(cover(&album), shown, "{chosen:?}");
        }

        // Another one was chosen elsewhere since.
        album.list(&json!({ "coverAssetId": seen, "coverInLibrary": false }));
        assert_eq!(cover(&album), (Some(seen_key), true));
    }

    /// Keeps what a reading brought, after which the album is read; false when it no longer counts.
    fn keeps(album: &Shared, reading: &Reading, items: &[Value]) -> bool {
        let items: Vec<AlbumItem> = serde_json::from_value(json!(items)).expect("items");
        let (store, user, mut seen) = (&album.home.store, album.home.anna.to_string(), Vec::new());
        let page = store.keep_entries(reading, &items, &user, &mut seen, &mut None).expect("page").is_some();
        assert_eq!(store.keep_read(reading, &seen, 1).expect("read").is_some(), page);
        assert_eq!(store.keep_added(reading, &seen).expect("added").is_some(), page);
        page
    }

    #[test]
    fn a_reading_from_before_a_change_of_the_user_does_not_take_it_back() {
        type Turn = fn(&Shared, i64, i64);
        let turns: [(&str, Turn); 3] = [
            ("removed", |album, theirs, _| {
                album.change(false, &[theirs]);
                album.home.send();
            }),
            ("added", |album, _, own| {
                album.change(true, &[own]);
                album.home.send();
            }),
            ("brought back", |album, theirs, _| {
                album.undo(album.change(false, &[theirs]));
                album.home.send();
                album.home.send();
            }),
        ];
        for (name, turn) in turns {
            // The refresh that lets go of the change ends before the reading does, or after it.
            for is_let_go in [false, true] {
                let mut album = Shared::new();
                let ((_, own), theirs) = (album.add(1), Uuid::now_v7());
                album.list(&json!({ "role": "contributor", "assetCount": 1 }));
                let old = [album.seen(theirs, Some(2))];
                album.read(&old);
                let key = album.keys()[0];

                let reading = album.begin();
                turn(&album, key, own);
                let shown = album.keys();
                if is_let_go {
                    album.list(&json!({ "name": "Sea" }));
                    album.home.sync(&json!({}));
                    assert_eq!(album.keys(), shown, "{name}");
                }
                // The undo was asked for once the server had the removal.
                let answer: &[Value] = if name == "brought back" { &[] } else { &old };
                assert!(!keeps(&album, &reading, answer), "{name}");
                assert_eq!(album.keys(), shown, "{name}, let go of: {is_let_go}");
                if is_let_go {
                    let outdated = album.home.store.outdated_albums(1).expect("outdated");
                    assert_eq!(outdated, [album.id.to_string()], "{name}: it still has to be read");
                }

                assert!(keeps(&album, &album.begin(), &[]), "{name}: one that begins later counts");
            }
        }
    }

    #[test]
    fn an_album_that_changed_while_it_was_read_is_read_again() {
        let mut album = Shared::new();
        let items = [album.seen(Uuid::now_v7(), Some(1))];
        album.list(&json!({ "assetCount": 1 }));
        album.read(&items);
        let outdated = |album: &Shared| album.home.store.outdated_albums(1).expect("outdated");

        let reading = album.begin();
        album.list(&json!({ "assetCount": 2 }));
        assert!(keeps(&album, &reading, &items), "what it brought is newer than what was there");
        assert_eq!(outdated(&album), [album.id.to_string()]);

        album.read(&items);
        assert_eq!(outdated(&album), [""; 0]);
    }

    #[test]
    fn a_reading_goes_on_whatever_becomes_of_other_albums() {
        let mut album = Shared::new();
        let (own, key) = album.add(1);
        album.list(&json!({ "role": "contributor" }));
        let reading = album.begin();
        let (other, ids) = (Uuid::now_v7().to_string(), vec![own.to_string()]);
        album.home.store.enqueue(&[Change::AddToAlbum { album: other, ids }]).expect("queued");
        album.home.send();
        // One that waits is put on top of what was read.
        album.change(true, &[key]);
        assert!(keeps(&album, &reading, &[]));
        assert_eq!(album.keys(), [key]);
    }

    #[test]
    fn what_only_the_list_tells_of_an_album_stays_as_the_user_left_it_until_it_comes() {
        let mut album = Shared::new();
        let ((own, own_key), seen) = (album.add(1), Uuid::now_v7());
        let old = json!({ "role": "owner", "smart": true, "coverAssetId": own, "coverInLibrary": true });
        album.list(&old);
        album.read(&[album.own(own), album.seen(seen, Some(2))]);
        let seen_key = album.keys()[1];
        let id = album.id.to_string();
        let shown = |album: &Shared| {
            let summary = album.summary();
            (summary.name, summary.cover, summary.is_cover_chosen)
        };

        album.home.store.enqueue_cover(&id, Some(seen_key)).expect("queued");
        let rename = Change::RenameAlbum { album: id.clone(), name: "Sea".to_owned() };
        album.home.store.enqueue(&[rename]).expect("queued");
        album.home.send();
        album.home.send();
        let changed = ("Sea".to_owned(), Some(seen_key), true);
        assert_eq!(shown(&album), changed);
        for _ in 0..2 {
            album.home.sync(&json!({}));
            assert_eq!(shown(&album), changed, "the server did not tell the list");
        }

        // From then on it is as the server says, whatever came of the changes there.
        assert!(album.list(&json!({})).changed);
        assert_eq!(shown(&album), ("Lake".to_owned(), Some(own_key), false));

        album.home.store.enqueue(&[Change::DeleteAlbum { album: id.clone() }]).expect("queued");
        album.home.send();
        album.home.sync(&json!({}));
        assert_eq!(album.home.store.albums().expect("albums"), []);
        album.list(&json!({}));
        assert_eq!(album.summary().name, "Lake");
    }

    #[test]
    fn what_the_sync_tells_of_an_album_needs_no_list() {
        let mut album = Shared::new();
        album.list(&json!({ "role": "owner" }));
        let synced =
            |name: &str| json!({ "albums": [{ "id": album.id, "name": name, "createdAt": "2026-12-01T10:00:00Z" }] });
        album.home.sync(&synced("Lake"));
        let rename = Change::RenameAlbum { album: album.id.to_string(), name: "Sea".to_owned() };
        album.home.store.enqueue(&[rename]).expect("queued");
        album.home.send();
        album.home.sync(&synced("Hut"));
        assert_eq!(album.summary().name, "Hut", "renamed elsewhere since");
    }

    #[test]
    fn a_refused_removal_shows_the_asset_again() {
        let mut album = Shared::new();
        let (own, own_key) = album.add(1);
        album.list(&json!({ "role": "contributor" }));
        album.read(&[album.own(own)]);
        album.queue(false, &[own]);
        assert_eq!(album.keys(), [0; 0]);
        album.home.refuse();
        assert_eq!(album.keys(), [own_key]);
    }

    #[test]
    fn goes_by_what_the_server_says_was_added_last() {
        let mut album = Shared::new();
        let ((own, own_key), (new, new_key)) = (album.add(1), album.add(2));
        let [first, second] = std::array::from_fn(|_| Uuid::now_v7());
        album.list(&json!({ "role": "contributor" }));
        album.read(&[album.own(own), album.seen(first, Some(2)), album.seen(second, Some(3))]);
        let id = album.id.to_string();
        let store = &album.home.store;
        let keys = album.keys();
        store.set_album_order(&id, AlbumOrder::Added).expect("order");
        let told = [first, own, second].map(|id| id.to_string());
        let reading = album.begin();
        let added = || store.keep_added(&reading, &told).expect("added").expect("counts").changed;
        assert!(added());
        assert!(!added(), "nothing new");
        assert_eq!(album.keys(), [keys[1], own_key, keys[2]]);

        album.queue(true, &[new]);
        assert_eq!(album.keys(), [new_key, keys[1], own_key, keys[2]]);
        assert_eq!(album.summary().cover, Some(new_key));
    }

    #[test]
    fn a_cover_only_the_album_shows_is_there_before_it_is_read() {
        let mut album = Shared::new();
        let (cover, other) = (Uuid::now_v7(), Uuid::now_v7());
        album.list(&json!({ "assetCount": 2, "coverAssetId": cover }));
        let key = album.summary().cover.expect("a cover");
        assert_eq!(album.home.store.seen_asset(key).expect("seen").map(|seen| seen.id), Some(cover.to_string()));
        assert_eq!(album.keys(), [0; 0], "it is not read");
        assert_eq!(album.summary().count, 2);

        album.read(&[album.seen(cover, Some(1)), album.seen(other, Some(2))]);
        assert_eq!(album.summary().cover, Some(key), "the same as it was");
        assert_eq!(album.keys()[0], key);

        let kept = album.list(&json!({ "coverAssetId": other, "coverChosen": true }));
        assert_eq!(kept, Kept { changed: true, removed: false });
        assert_eq!(album.summary().cover, Some(album.keys()[1]));
    }

    #[test]
    fn a_chosen_cover_shows_at_once_and_goes_back_when_refused() {
        let mut album = Shared::new();
        let ((own, own_key), seen) = (album.add(1), Uuid::now_v7());
        let synced = json!({ "id": album.id, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z" });
        album.home.sync(&json!({ "albums": [synced] }));
        album.list(&json!({ "role": "owner", "coverAssetId": own, "coverInLibrary": true }));
        album.read(&[album.own(own), album.seen(seen, Some(2))]);
        album.queue(true, &[own]);
        album.home.send();
        let seen_key = album.keys()[1];
        let cover = |album: &Shared| (album.summary().cover, album.summary().is_cover_chosen);
        let choose = |album: &Shared, key| album.home.store.enqueue_cover(&album.id.to_string(), key);
        assert_eq!(cover(&album), (Some(own_key), false));

        // What another one shows there can stand for the album as well.
        choose(&album, Some(seen_key)).expect("in the album");
        assert_eq!(cover(&album), (Some(seen_key), true));
        album.home.refuse();
        assert_eq!(cover(&album), (Some(own_key), false));

        choose(&album, Some(seen_key)).expect("in the album");
        album.home.send();
        assert_eq!(cover(&album), (Some(seen_key), true), "the list of albums does not tell of it yet");
        choose(&album, Some(own_key)).expect("in the album");
        assert_eq!(cover(&album), (Some(own_key), true));
        choose(&album, None).expect("queued");
        assert_eq!(cover(&album), (Some(own_key), false), "the server picks again");
        album.home.refuse();
        album.home.refuse();
        assert_eq!(cover(&album), (Some(seen_key), true));

        // Out of the album, it stands for it no longer.
        album.change(false, &[seen_key]);
        assert_eq!(cover(&album), (Some(own_key), false));
        assert!(matches!(choose(&album, Some(seen_key)), Err(Error::NotInAlbum)));
        let (_, elsewhere) = album.add(3);
        assert!(matches!(choose(&album, Some(elsewhere)), Err(Error::NotInAlbum)));
    }

    #[test]
    fn the_cover_of_an_unread_album_goes_with_the_next() {
        let mut album = Shared::new();
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        album.list(&json!({ "coverAssetId": first }));
        assert_eq!(album.list(&json!({ "coverAssetId": second })), Kept { changed: true, removed: true });
        assert!(!album.home.store.is_seen(&first.to_string()).expect("seen"));
        assert!(album.home.store.is_seen(&second.to_string()).expect("seen"));
    }

    #[test]
    fn reads_again_what_was_read_and_changed_or_is_old() {
        let mut album = Shared::new();
        let outdated = |album: &Shared, now| album.home.store.outdated_albums(now).expect("outdated");
        album.list(&json!({ "assetCount": 1 }));
        assert_eq!(outdated(&album, i64::MAX / 2), [""; 0], "never read");
        album.read(&[album.seen(Uuid::now_v7(), Some(1))]);
        assert_eq!(outdated(&album, 2), [""; 0]);
        assert_eq!(outdated(&album, READ_KEEPS + 2), [album.id.to_string()]);
        album.list(&json!({ "assetCount": 2 }));
        assert_eq!(outdated(&album, 2), [album.id.to_string()]);
    }

    #[test]
    fn tells_about_given_assets_wherever_they_are_seen() {
        let mut album = Shared::new();
        let (first, _) = album.add(1);
        let (second, trashed) = album.add(2);
        album.list(&json!({}));
        album.read(&[album.own(first), album.seen(Uuid::now_v7(), Some(3)), album.own(second)]);
        let shown = album.rows();
        let through = shown.iter().find(|row| row.key >= ENTRY_KEYS).expect("seen");
        let keys: Vec<i64> = shown.iter().rev().map(|row| row.key).collect();

        let given = album.home.store.assets(&[&keys[..], &[4711, ENTRY_KEYS + 99]].concat()).expect("assets");
        assert_eq!(given.iter().map(|row| row.key).collect::<Vec<_>>(), keys, "in the order asked for");
        assert_eq!(*given.iter().find(|row| row.key == through.key).expect("seen"), *through);
        assert_eq!(album.home.store.assets(&[]).expect("none"), []);

        album.home.store.enqueue(&[Change::Trash { ids: vec![second.to_string()] }]).expect("trash");
        assert!(album.home.store.assets(&keys).expect("assets").iter().all(|row| row.key != trashed));
        album.read(&[album.own(first)]);
        let left = album.home.store.assets(&keys).expect("assets");
        assert_eq!(left.len(), 1, "the album no longer shows what others had in it");
    }

    #[test]
    fn signing_out_leaves_nothing_of_others() {
        let mut album = Shared::new();
        let (cover, seen) = (Uuid::now_v7(), Uuid::now_v7());
        album.list(&json!({ "coverAssetId": cover }));
        album.read(&[album.seen(seen, Some(1))]);
        let key = album.keys()[0];

        album.home.store.clear().expect("clear");

        assert_eq!(album.home.store.albums().expect("albums"), []);
        assert_eq!(album.home.store.seen_asset(key).expect("seen"), None);
        let connection = lock(&album.home.store.reader);
        let left = "SELECT (SELECT COUNT(*) FROM online_albums) + (SELECT COUNT(*) FROM online_entries)";
        assert_eq!(connection.query_row(left, [], |row| row.get::<_, i64>(0)).expect("count"), 0);
    }

    /// QML holds a key as a double, and both kinds are told apart by it.
    #[test]
    #[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "what QML does with a key")]
    fn keys_of_assets_and_entries_never_meet_and_survive_the_interface() {
        let mut album = Shared::new();
        // As high as a store could ever count its assets.
        let highest = ENTRY_KEYS - 1;
        let (own, _) = album.add(1);
        lock(&album.home.store.writer)
            .execute("UPDATE assets SET key = ?1 WHERE id = ?2", params![highest, own.to_string()])
            .expect("key");
        album.list(&json!({}));
        album.read(&[album.own(own), album.seen(Uuid::now_v7(), Some(2))]);

        let keys = album.keys();
        assert_eq!(keys, [highest, ENTRY_KEYS + 2], "entries count from one");
        assert_eq!(album.home.store.seen_asset(highest).expect("seen"), None);
        for key in [highest, ENTRY_KEYS, ENTRY_KEYS + 1, 2 * ENTRY_KEYS] {
            assert_eq!(key as f64 as i64, key);
        }
        assert_ne!((2 * ENTRY_KEYS + 1) as f64 as i64, 2 * ENTRY_KEYS + 1, "the end of what a double can tell apart");
    }
}
