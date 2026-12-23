//! The store as the mirror of an Elea server: sync pages applied in order, each in one transaction with its cursor.

use elea_protocol::{
    AlbumEntry, AssetKind, AssetSummary, Library, LibraryKind, ResourceRole, Stack, SyncPage, Tombstone,
};
use rusqlite::{Transaction, params};

use super::{Store, average_color, lock, replay};
use crate::error::Result;

/// Where the sync with the server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyncState {
    /// Where the next page starts; from the beginning without one.
    pub cursor: Option<String>,
    /// The pages bring everything again, and what they leave out goes after the last one.
    pub resyncing: bool,
}

/// What the sync records as seen while resyncing.
#[derive(Debug, Clone, Copy)]
enum Kind {
    User,
    Library,
    Stack,
    Asset,
    Album,
    AlbumAsset,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Library => "library",
            Self::Stack => "stack",
            Self::Asset => "asset",
            Self::Album => "album",
            Self::AlbumAsset => "album_asset",
        }
    }
}

impl Store {
    pub fn sync_state(&self) -> Result<SyncState> {
        let connection = lock(&self.reader);
        Ok(connection.query_row("SELECT cursor, resyncing FROM sync_state", [], |row| {
            Ok(SyncState { cursor: row.get(0)?, resyncing: row.get(1)? })
        })?)
    }

    /// Starts the sync over from the first page, keeping what the store holds until the last page shows what is
    /// gone. A resync that a crash interrupted goes on from where it stood. Like [`Store::apply_page`], it does nothing
    /// and says so when the store was cleared since the refresh of `epoch` began.
    pub fn begin_resync(&self, epoch: i64) -> Result<bool> {
        let mut connection = lock(&self.writer);
        if self.is_outdated(epoch) {
            return Ok(false);
        }
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM resync_seen", [])?;
        transaction.execute("UPDATE sync_state SET cursor = NULL, resyncing = 1", [])?;
        transaction.commit()?;
        Ok(true)
    }

    /// Applies one page: its tombstones, then its rows, then its cursor, with the queued changes on top again. After
    /// the last page, changes sent before the refresh of `epoch` began are dropped, and a resync removes what the
    /// pages did not bring. `false` if the store was cleared since that refresh began: the page is of another account.
    pub fn apply_page(&self, page: &SyncPage, epoch: i64) -> Result<bool> {
        let mut connection = lock(&self.writer);
        if self.is_outdated(epoch) {
            return Ok(false);
        }
        let transaction = connection.transaction()?;
        let resyncing: bool = transaction.query_row("SELECT resyncing FROM sync_state", [], |row| row.get(0))?;
        // An asset that moved left one library and comes in the other, sometimes a page later; it keeps its key.
        transaction.execute_batch("CREATE TEMP TABLE IF NOT EXISTS departed (id TEXT PRIMARY KEY, key INTEGER)")?;
        for tombstone in &page.tombstones {
            bury(&transaction, tombstone)?;
        }
        let seen = |kind: Kind, id: &str| -> rusqlite::Result<()> {
            if resyncing {
                transaction.execute(
                    "INSERT OR IGNORE INTO resync_seen (kind, id) VALUES (?1, ?2)",
                    params![kind.name(), id],
                )?;
            }
            Ok(())
        };
        for user in &page.users {
            let id = user.id.to_string();
            transaction.execute(
                "INSERT INTO users (id, name) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET name = excluded.name",
                params![id, user.name],
            )?;
            seen(Kind::User, &id)?;
        }
        for library in &page.libraries {
            put_library(&transaction, library)?;
            seen(Kind::Library, &library.id.to_string())?;
        }
        for stack in &page.stacks {
            put_stack(&transaction, stack)?;
            seen(Kind::Stack, &stack.id.to_string())?;
        }
        for asset in &page.assets {
            put_asset(&transaction, asset)?;
            seen(Kind::Asset, &asset.id.to_string())?;
        }
        for album in &page.albums {
            let id = album.id.to_string();
            transaction.execute(
                "INSERT INTO albums (id, name, description, asset_count, updated_at, shared, summarized_here)
                 VALUES (?1, ?2, '', 0, ?3, 0, 1)
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name",
                params![id, album.name, album.created_at.unix_timestamp()],
            )?;
            seen(Kind::Album, &id)?;
        }
        for entry in &page.album_assets {
            put_album_entry(&transaction, entry)?;
            seen(Kind::AlbumAsset, &format!("{}/{}", entry.album_id, entry.asset_id))?;
        }
        transaction.execute("UPDATE sync_state SET cursor = ?1", [&page.cursor])?;
        if !page.has_more {
            if resyncing {
                remove_unseen(&transaction)?;
            }
            transaction.execute("DELETE FROM departed", [])?;
            transaction.execute("DELETE FROM changes WHERE sent_epoch <= ?1", [epoch])?;
        }
        replay(&transaction)?;
        transaction.commit()?;
        Ok(true)
    }
}

fn bury(transaction: &Transaction<'_>, tombstone: &Tombstone) -> rusqlite::Result<()> {
    match tombstone {
        Tombstone::Library(gone) => {
            let id = gone.id.to_string();
            transaction.execute(
                "DELETE FROM members WHERE asset_id IN (SELECT id FROM assets WHERE library_id = ?1)",
                [&id],
            )?;
            transaction.execute(
                "DELETE FROM resources WHERE asset_id IN (SELECT id FROM assets WHERE library_id = ?1)",
                [&id],
            )?;
            transaction.execute("DELETE FROM assets WHERE library_id = ?1", [&id])?;
            transaction.execute("DELETE FROM stacks WHERE library_id = ?1", [&id])?;
            transaction.execute("DELETE FROM libraries WHERE id = ?1", [&id])?;
        }
        Tombstone::Asset(gone) => {
            let id = gone.id.to_string();
            transaction
                .execute("INSERT OR REPLACE INTO departed (id, key) SELECT id, key FROM assets WHERE id = ?1", [&id])?;
            transaction.execute("DELETE FROM members WHERE asset_id = ?1", [&id])?;
            transaction.execute("DELETE FROM resources WHERE asset_id = ?1", [&id])?;
            transaction.execute("DELETE FROM assets WHERE id = ?1", [&id])?;
        }
        Tombstone::Stack(gone) => {
            let id = gone.id.to_string();
            transaction.execute("UPDATE assets SET stack_id = NULL WHERE stack_id = ?1", [&id])?;
            transaction.execute("DELETE FROM stacks WHERE id = ?1", [&id])?;
        }
        Tombstone::Album(gone) => {
            let id = gone.id.to_string();
            transaction.execute("DELETE FROM members WHERE collection = ?1", [album_collection(&id)])?;
            transaction.execute("DELETE FROM albums WHERE id = ?1", [&id])?;
        }
        Tombstone::AlbumAsset(gone) => {
            transaction.execute(
                "DELETE FROM members WHERE collection = ?1 AND asset_id = ?2",
                [album_collection(&gone.album_id.to_string()), gone.asset_id.to_string()],
            )?;
        }
    }
    Ok(())
}

fn put_library(transaction: &Transaction<'_>, library: &Library) -> rusqlite::Result<()> {
    let id = library.id.to_string();
    let kind = match library.kind {
        LibraryKind::Personal => "personal",
        LibraryKind::Shared => "shared",
    };
    transaction.execute(
        "INSERT INTO libraries (id, kind, name) VALUES (?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, name = excluded.name",
        params![id, kind, library.name],
    )?;
    transaction.execute("DELETE FROM library_members WHERE library_id = ?1", [&id])?;
    let mut insert = transaction
        .prepare_cached("INSERT INTO library_members (library_id, position, user_id) VALUES (?1, ?2, ?3)")?;
    for (position, member) in (0_i64..).zip(&library.members) {
        insert.execute(params![id, position, member.id.to_string()])?;
    }
    Ok(())
}

fn put_stack(transaction: &Transaction<'_>, stack: &Stack) -> rusqlite::Result<()> {
    let kind = match stack.kind {
        elea_protocol::StackKind::Burst => "burst",
        elea_protocol::StackKind::Bracket => "bracket",
    };
    transaction.execute(
        "INSERT INTO stacks (id, library_id, kind, key_asset_id) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, kind = excluded.kind,
            key_asset_id = excluded.key_asset_id",
        params![stack.id.to_string(), stack.library_id.to_string(), kind, stack.key_asset_id.to_string()],
    )?;
    Ok(())
}

/// Writes an asset with its resources, keeping the local key of an asset the store has or had until this sync.
fn put_asset(transaction: &Transaction<'_>, asset: &AssetSummary) -> rusqlite::Result<()> {
    let id = asset.id.to_string();
    // Placed by its local capture time, as UTC plus offset; without one by when it arrived.
    let (taken_at, utc_offset) = match asset.capture {
        Some(capture) => {
            let offset = i64::from(capture.offset_seconds.unwrap_or(0));
            (capture.local.assume_utc().unix_timestamp() - offset, offset)
        }
        None => (asset.created_at.unix_timestamp(), 0),
    };
    let ratio = match (asset.width, asset.height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => f64::from(width) / f64::from(height),
        _ => 1.0,
    };
    // The server plays a Live Photo's motion as the video of the asset itself.
    // The sync carries the place, not where exactly the asset was taken, so it stands where the place is.
    let place = asset.place.as_ref();
    let live = asset.kind == AssetKind::Image
        && asset
            .resources
            .iter()
            .any(|resource| matches!(resource.role, ResourceRole::PairedVideo | ResourceRole::FullSizePairedVideo));
    transaction
        .prepare_cached(
            "INSERT INTO assets (id, owner_id, taken_at, utc_offset, uploaded_at, ratio, thumbhash, color, is_video,
                duration_ms, is_favorite, visibility, is_trashed, live_video_id, library_id, stack_id,
                primary_resource_id, city, country_code, latitude, longitude, key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                (SELECT key FROM departed WHERE id = ?1 AND key NOT IN (SELECT key FROM assets)))
             ON CONFLICT (id) DO UPDATE SET owner_id = excluded.owner_id, taken_at = excluded.taken_at,
                utc_offset = excluded.utc_offset, uploaded_at = excluded.uploaded_at, ratio = excluded.ratio,
                thumbhash = excluded.thumbhash, color = excluded.color, is_video = excluded.is_video,
                duration_ms = excluded.duration_ms, is_favorite = excluded.is_favorite,
                visibility = excluded.visibility, is_trashed = excluded.is_trashed,
                live_video_id = excluded.live_video_id, library_id = excluded.library_id,
                stack_id = excluded.stack_id, primary_resource_id = excluded.primary_resource_id,
                city = excluded.city, country_code = excluded.country_code, latitude = excluded.latitude,
                longitude = excluded.longitude",
        )?
        .execute(params![
            id,
            asset.contributor_id.to_string(),
            taken_at,
            utc_offset,
            asset.created_at.unix_timestamp(),
            ratio,
            asset.thumbhash,
            average_color(asset.thumbhash.as_deref()),
            asset.kind == AssetKind::Video,
            asset.duration_ms.and_then(|duration| i64::try_from(duration).ok()),
            asset.favourite,
            if asset.archived { "archive" } else { "timeline" },
            asset.trashed_at.is_some(),
            live.then_some(&id),
            asset.library_id.to_string(),
            asset.stack_id.map(|stack| stack.to_string()),
            asset.primary_resource_id.to_string(),
            place.map(|place| &place.city),
            place.map(|place| &place.country_code),
            place.map(|place| place.latitude),
            place.map(|place| place.longitude),
        ])?;
    transaction.execute("DELETE FROM resources WHERE asset_id = ?1", [&id])?;
    let mut insert = transaction.prepare_cached(
        "INSERT INTO resources (id, asset_id, sha256, original_filename) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET asset_id = excluded.asset_id, sha256 = excluded.sha256,
            original_filename = excluded.original_filename",
    )?;
    for resource in &asset.resources {
        insert.execute(params![resource.id.to_string(), id, resource.sha256, resource.original_filename])?;
    }
    Ok(())
}

fn put_album_entry(transaction: &Transaction<'_>, entry: &AlbumEntry) -> rusqlite::Result<()> {
    transaction.execute(
        "INSERT INTO members (collection, asset_id, added_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (collection, asset_id) DO UPDATE SET added_at = excluded.added_at",
        params![
            album_collection(&entry.album_id.to_string()),
            entry.asset_id.to_string(),
            entry.added_at.unix_timestamp()
        ],
    )?;
    Ok(())
}

/// Ends a resync: what its pages did not bring is gone on the server.
fn remove_unseen(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction.execute_batch(
        "DELETE FROM users WHERE id NOT IN (SELECT id FROM resync_seen WHERE kind = 'user');
         DELETE FROM libraries WHERE id NOT IN (SELECT id FROM resync_seen WHERE kind = 'library');
         DELETE FROM stacks WHERE id NOT IN (SELECT id FROM resync_seen WHERE kind = 'stack');
         DELETE FROM assets WHERE id NOT IN (SELECT id FROM resync_seen WHERE kind = 'asset');
         DELETE FROM resources WHERE asset_id NOT IN (SELECT id FROM assets);
         DELETE FROM albums WHERE id NOT IN (SELECT id FROM resync_seen WHERE kind = 'album');
         DELETE FROM members WHERE NOT EXISTS (
            SELECT 1 FROM resync_seen s
            WHERE s.kind = 'album_asset' AND s.id = substr(members.collection, 7) || '/' || members.asset_id);
         DELETE FROM resync_seen;
         UPDATE sync_state SET resyncing = 0;",
    )
}

fn album_collection(album_id: &str) -> String {
    crate::store::Collection::Album(album_id).key()
}
