//! What the store knows of albums.

use std::cmp::Reverse;
use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use super::entries::{BEYOND_SYNC, ENTRY_KEYS, NOT_SYNCED, SEEN_THROUGH, seen_columns, seen_key};
use super::{COLUMNS, Store, asset_row, insert_change, lock};
use crate::changes::{AlbumUndo, Change};
use crate::error::{Error, Result};
use crate::model::{AlbumOrder, AlbumRole, AlbumSummary, AssetRow, flags};

/// The assets of the user's libraries in the album `?1` with when they were added: what the server told and queued
/// changes add, without what they take out. What is on its way to the server has neither time nor place. The place,
/// from the one added last on, is told alone of albums beyond the sync.
fn members() -> String {
    format!(
        "SELECT m.asset_id, m.added_at, (
            SELECT o.added_place FROM online_entries o WHERE o.album_id = ?1 AND o.asset_id = m.asset_id) AS place
         FROM members m WHERE m.collection = 'album:' || ?1 AND m.is_shown = 1
         UNION ALL
         SELECT o.asset_id, NULL, o.added_place FROM online_entries o JOIN online_albums l ON l.id = o.album_id
         WHERE o.album_id = ?1 AND o.is_listed = 1 AND o.is_shown = 1 AND {NOT_SYNCED}
            AND NOT EXISTS (
                SELECT 1 FROM members m WHERE m.collection = 'album:' || ?1 AND m.asset_id = o.asset_id)"
    )
}

/// What tells which of the [`members`] `m` was added later.
const ADDED: &str = "m.place IS NOT NULL, m.place, m.added_at IS NOT NULL, m.added_at DESC";

impl AlbumOrder {
    const ALL: [Self; 3] = [Self::Oldest, Self::Newest, Self::Added];

    fn name(self) -> &'static str {
        match self {
            Self::Oldest => "oldest",
            Self::Newest => "newest",
            Self::Added => "added",
        }
    }

    /// For the rows [`Store::album`] reads.
    fn clause(self) -> &'static str {
        match self {
            Self::Oldest => "local_time, key",
            Self::Newest => "local_time DESC, key DESC",
            Self::Added => "place IS NOT NULL, place, added_at IS NOT NULL, added_at DESC, key DESC",
        }
    }
}

impl Store {
    /// Adds the assets with these keys to an album, or takes them out, and queues that in parts of at most `most`.
    /// Returns what takes it back, the last first; nothing for those it left as they were.
    pub fn enqueue_in_album(&self, album: &str, keys: &[i64], adds: bool, most: usize) -> Result<Vec<AlbumUndo>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let shown = ids_in(&transaction, album)?;
        let mut ids = Vec::new();
        for key in keys {
            ids.extend(id_of(&transaction, album, *key)?.filter(|id| shown.contains(id) != adds));
        }
        let mut undo = Vec::new();
        for part in ids.chunks(most) {
            let part = AlbumUndo { command: Uuid::now_v7(), album: album.to_owned(), added: adds, ids: part.to_vec() };
            insert_change(&transaction, &part.clone().change(), Some(part.command))?;
            undo.push(part);
        }
        transaction.commit()?;
        undo.reverse();
        Ok(undo)
    }

    /// Has an album shown by the asset with this key, or by the one the server picks, and queues that.
    pub fn enqueue_cover(&self, album: &str, key: Option<i64>) -> Result<()> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let id = match key {
            Some(key) => {
                let shown = ids_in(&transaction, album)?;
                Some(id_of(&transaction, album, key)?.filter(|id| shown.contains(id)).ok_or(Error::NotInAlbum)?)
            }
            None => None,
        };
        insert_change(&transaction, &Change::AlbumCover { album: album.to_owned(), id }, None)?;
        transaction.commit()?;
        Ok(())
    }
}

/// Everything the album shows, by its id.
fn ids_in(transaction: &Transaction<'_>, album: &str) -> rusqlite::Result<HashSet<String>> {
    transaction
        .prepare_cached(&format!(
            "SELECT asset_id FROM ({}) UNION SELECT o.asset_id FROM online_entries o WHERE {SEEN_THROUGH}",
            members()
        ))?
        .query_map([album], |row| row.get(0))?
        .collect()
}

/// The id of what has this `key`, in the user's libraries or in the album alone.
fn id_of(transaction: &Transaction<'_>, album: &str, key: i64) -> rusqlite::Result<Option<String>> {
    transaction
        .prepare_cached(
            "SELECT id FROM assets WHERE key = ?1
             UNION ALL SELECT asset_id FROM online_entries WHERE number = ?1 - ?2 AND album_id = ?3",
        )?
        .query_row(params![key, ENTRY_KEYS, album], |row| row.get(0))
        .optional()
}

/// What the list of albums on the server says of one.
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the album")]
struct Told {
    role: AlbumRole,
    owner: String,
    members: u32,
    is_smart: bool,
    lacks_criteria: bool,
    /// As many as the server says it has beside those known here.
    others: Option<u32>,
    count: u32,
    newest_at: Option<i64>,
    cover: Option<String>,
    is_cover_in_library: bool,
    is_cover_chosen: bool,
    is_read: bool,
}

/// What of an album is known here: how many assets, and when the first and the last were taken.
#[derive(Default)]
struct Known {
    count: u32,
    start: Option<i64>,
    end: Option<i64>,
}

impl Store {
    /// How the album is shown here: as the user chose, else the oldest first; one of Immich always the newest first.
    pub fn album_order(&self, id: &str) -> Result<AlbumOrder> {
        let connection = lock(&self.reader);
        order_of(&connection, id)
    }

    pub fn set_album_order(&self, id: &str, order: AlbumOrder) -> Result<()> {
        lock(&self.writer).execute(
            "INSERT OR REPLACE INTO album_orders (album_id, shown_by) VALUES (?1, ?2)",
            params![id, order.name()],
        )?;
        Ok(())
    }

    /// What the album shows, with what the user may do with it there. What it alone leads to is in none of the user's
    /// libraries, so no other part of the store knows it.
    pub(super) fn album(&self, id: &str) -> Result<Vec<AssetRow>> {
        let connection = lock(&self.reader);
        let order = order_of(&connection, id)?.clause();
        let sql = format!(
            "WITH shown(key, local_time, c2, c3, c4, c5, c6, c7, c8, c9, c10, c11, c12, c13, may, place, added_at) AS (
                SELECT {COLUMNS}, {} + {} * CASE WHEN l.id IS NULL THEN 1 WHEN l.is_smart = 1 THEN 0
                    WHEN l.role = 'owner' THEN 1 ELSE IFNULL(o.can_remove, 1) END, m.place, m.added_at
                FROM ({}) m JOIN assets a ON a.id = m.asset_id
                LEFT JOIN online_albums l ON l.id = ?1
                LEFT JOIN online_entries o ON o.album_id = ?1 AND o.asset_id = m.asset_id AND o.is_listed = 1
                WHERE a.is_trashed = 0
                UNION ALL
                SELECT {}, o.added_place, NULL FROM online_entries o WHERE {SEEN_THROUGH})
             SELECT * FROM shown ORDER BY {order}",
            flags::SAVABLE,
            flags::REMOVABLE,
            members(),
            seen_columns(),
        );
        let mut statement = connection.prepare_cached(&sql)?;
        let rows = statement.query_map([id], |row| {
            let mut asset = asset_row(row)?;
            asset.flags |= row.get::<_, u32>(14)?;
            Ok(asset)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The user's albums and those shared with them, the one with the newest photo first.
    pub fn albums(&self) -> Result<Vec<AlbumSummary>> {
        let mut connection = lock(&self.reader);
        // What the server told and what is queued belong together.
        let connection = connection.transaction()?;
        let mut albums = albums_of_immich(&connection)?;
        // Of the user's own ones, only the sync tells for sure whether they are still there, except for smart albums. On
        // top comes what is queued.
        let mirrored: Vec<(String, String, bool)> = connection
            .prepare_cached(&format!(
                "WITH queued AS (
                    SELECT id, change ->> '$.kind' AS kind, change ->> '$.album' AS album, change ->> '$.name' AS name
                    FROM changes WHERE change ->> '$.kind' IN ('create_album', 'rename_album', 'delete_album')
                 ), there AS (
                    SELECT id, name, 1 AS is_mirrored FROM albums WHERE summarized_here = 1
                    UNION ALL
                    SELECT l.id, l.name, 0 FROM online_albums l
                    WHERE {NOT_SYNCED} AND l.id NOT IN (SELECT id FROM albums)
                    UNION ALL
                    SELECT q.album, q.name, 1 FROM queued q
                    WHERE q.kind = 'create_album' AND q.album NOT IN (SELECT id FROM albums)
                 )
                 SELECT t.id, IFNULL((
                    SELECT q.name FROM queued q WHERE q.kind = 'rename_album' AND q.album = t.id
                    ORDER BY q.id DESC LIMIT 1), t.name), t.is_mirrored
                 FROM there t
                 WHERE NOT EXISTS (SELECT 1 FROM queued q WHERE q.kind = 'delete_album' AND q.album = t.id)"
            ))?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, name, is_mirrored) in mirrored {
            albums.push(summary(&connection, id, name, is_mirrored)?);
        }
        albums.sort_by_cached_key(|album| (album.end.is_none(), Reverse(album.end), album.name.to_lowercase()));
        Ok(albums)
    }
}

/// Immich counts its albums itself.
fn albums_of_immich(connection: &Connection) -> rusqlite::Result<Vec<AlbumSummary>> {
    connection
        .prepare_cached(
            "SELECT al.id, al.name, al.asset_count, a.key, al.start_at, al.end_at, al.shared
             FROM albums al LEFT JOIN assets a ON a.id = al.cover_id WHERE al.summarized_here = 0",
        )?
        .query_map([], |row| {
            Ok(AlbumSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                count: row.get(2)?,
                cover: row.get(3)?,
                is_cover_chosen: false,
                start: row.get(4)?,
                end: row.get(5)?,
                shared: row.get(6)?,
                role: AlbumRole::Owner,
                owner: None,
                members: 0,
                is_smart: false,
                lacks_criteria: false,
                is_read: true,
            })
        })?
        .collect()
}

fn summary(connection: &Connection, id: String, name: String, is_mirrored: bool) -> rusqlite::Result<AlbumSummary> {
    let told = told(connection, &id)?;
    let own = connection
        .prepare_cached(&format!(
            "SELECT COUNT(*), MIN(a.taken_at + a.utc_offset), MAX(a.taken_at + a.utc_offset)
             FROM ({}) m JOIN assets a ON a.id = m.asset_id WHERE a.is_trashed = 0",
            members()
        ))?
        .query_row([&id], known)?;
    let is_read = told.as_ref().is_none_or(|told| told.is_read);
    let others = if is_read {
        let sql =
            format!("SELECT COUNT(*), MIN(o.taken_at), MAX(o.taken_at) FROM online_entries o WHERE {SEEN_THROUGH}");
        connection.prepare_cached(&sql)?.query_row([&id], known)?
    } else {
        let told = told.as_ref();
        let counted = counted(connection, &id)?;
        Known {
            count: told.map_or(0, |told| told.others.unwrap_or_else(|| told.count.saturating_sub(counted))),
            start: None,
            end: told.and_then(|told| told.newest_at),
        }
    };
    let (cover, is_cover_chosen) = cover(connection, &id, told.as_ref(), is_mirrored)?.unzip();
    let role = told.as_ref().map_or(AlbumRole::Owner, |told| told.role);
    let members = told.as_ref().map_or(0, |told| told.members);
    Ok(AlbumSummary {
        id,
        name,
        count: own.count + others.count,
        cover,
        is_cover_chosen: is_cover_chosen.unwrap_or_default(),
        start: if is_read { own.start.into_iter().chain(others.start).min() } else { None },
        end: own.end.max(others.end),
        shared: role != AlbumRole::Owner || members > 0,
        role,
        members,
        is_smart: told.as_ref().is_some_and(|told| told.is_smart),
        lacks_criteria: told.as_ref().is_some_and(|told| told.lacks_criteria),
        owner: told.filter(|_| role != AlbumRole::Owner).map(|told| told.owner),
        is_read,
    })
}

/// How many of the user's own assets the server counts in the album, as far as is known here.
pub(super) fn counted(connection: &Connection, album: &str) -> rusqlite::Result<u32> {
    connection
        .prepare_cached(
            "SELECT COUNT(*) FROM assets a WHERE a.server_is_trashed = 0 AND a.id IN (
                SELECT asset_id FROM members WHERE collection = 'album:' || ?1 AND on_server = 1
                UNION SELECT asset_id FROM online_entries WHERE album_id = ?1 AND is_listed = 1)",
        )?
        .query_row([album], |row| row.get(0))
}

fn known(row: &rusqlite::Row<'_>) -> rusqlite::Result<Known> {
    Ok(Known { count: row.get(0)?, start: row.get(1)?, end: row.get(2)? })
}

fn told(connection: &Connection, id: &str) -> rusqlite::Result<Option<Told>> {
    connection
        .prepare_cached(&format!(
            "SELECT role, owner, members, is_smart, lacks_criteria, count, newest_at, cover_asset_id,
                is_cover_in_library, is_cover_chosen, read_at IS NOT NULL OR NOT {BEYOND_SYNC},
                MAX(others, 0)
             FROM online_albums l WHERE id = ?1"
        ))?
        .query_row([id], |row| {
            Ok(Told {
                role: match row.get_ref(0)?.as_str()? {
                    "owner" => AlbumRole::Owner,
                    "contributor" => AlbumRole::Contributor,
                    _ => AlbumRole::Viewer,
                },
                owner: row.get(1)?,
                members: row.get(2)?,
                is_smart: row.get(3)?,
                lacks_criteria: row.get(4)?,
                count: row.get(5)?,
                newest_at: row.get(6)?,
                cover: row.get(7)?,
                is_cover_in_library: row.get(8)?,
                is_cover_chosen: row.get(9)?,
                is_read: row.get(10)?,
                others: row.get(11)?,
            })
        })
        .optional()
}

/// The one its owner chose, here or anywhere, else the one the server picked, else the one added last, and whether it was
/// chosen. The sync knows better than the list of albums what was added last of the user's own libraries, and what is on
/// its way into the album came after either. A choice counts from the queue also once the server has it, since the list
/// kept last may be from before.
fn cover(
    connection: &Connection,
    id: &str,
    told: Option<&Told>,
    is_mirrored: bool,
) -> rusqlite::Result<Option<(i64, bool)>> {
    let queued: Option<Option<String>> = connection
        .prepare_cached(
            "SELECT change ->> '$.id' FROM changes
             WHERE change ->> '$.kind' = 'album_cover' AND change ->> '$.album' = ?1
             ORDER BY id DESC LIMIT 1",
        )?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let chosen = match (&queued, told) {
        (Some(queued), _) => queued.as_deref(),
        (None, Some(told)) => told.cover.as_deref().filter(|_| told.is_cover_chosen),
        (None, None) => None,
    };
    if let Some(asset) = chosen
        && let Some(key) = shown_key(connection, id, asset)?
    {
        return Ok(Some((key, true)));
    }
    let last: Option<(i64, bool)> = connection
        .prepare_cached(&format!(
            "SELECT a.key, m.place IS NULL AND m.added_at IS NULL AND EXISTS (
                SELECT 1 FROM members w
                WHERE w.collection = 'album:' || ?1 AND w.asset_id = m.asset_id AND w.on_server = 0)
             FROM ({}) m JOIN assets a ON a.id = m.asset_id
             WHERE a.is_trashed = 0 ORDER BY {ADDED}, a.key DESC LIMIT 1",
            members()
        ))?
        .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    // One that was chosen is above, or no longer the cover.
    let picked = match told {
        Some(Told { cover: Some(asset), is_cover_in_library, is_cover_chosen: false, .. })
            if !(*is_cover_in_library && is_mirrored) =>
        {
            shown_key(connection, id, asset)?
        }
        _ => None,
    };
    let cover = match last {
        Some((waiting, true)) => Some(waiting),
        last => picked.or(last.map(|(key, _)| key)),
    };
    Ok(cover.map(|key| (key, false)))
}

/// The key of the asset `id` as `album` shows it. While the album is not read, the server knows best whether it does.
fn shown_key(connection: &Connection, album: &str, id: &str) -> rusqlite::Result<Option<i64>> {
    let own: Option<i64> = connection
        .prepare_cached(
            "SELECT a.key FROM assets a WHERE a.id = ?2 AND a.is_trashed = 0
                AND NOT EXISTS (
                    SELECT 1 FROM members m
                    WHERE m.collection = 'album:' || ?1 AND m.asset_id = ?2 AND m.is_shown = 0)
                AND NOT EXISTS (
                    SELECT 1 FROM online_entries o
                    WHERE o.album_id = ?1 AND o.asset_id = ?2 AND o.is_shown = 0)",
        )?
        .query_row([album, id], |row| row.get(0))
        .optional()?;
    if own.is_some() { Ok(own) } else { seen_key(connection, album, id) }
}

fn order_of(connection: &Connection, id: &str) -> Result<AlbumOrder> {
    let chosen: Option<String> = connection
        .prepare_cached("SELECT shown_by FROM album_orders WHERE album_id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    if let Some(order) = chosen.and_then(|name| AlbumOrder::ALL.into_iter().find(|order| order.name() == name)) {
        return Ok(order);
    }
    let of_immich: bool = connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM albums WHERE id = ?1 AND summarized_here = 0)")?
        .query_row([id], |row| row.get(0))?;
    Ok(if of_immich { AlbumOrder::Newest } else { AlbumOrder::Oldest })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use crate::changes::Change;
    use crate::model::{AlbumOrder, LibraryFilter, Scope};
    use crate::store::mirror::tests::Household;

    /// An album of three photos, in the order they were taken; the second was added first and the first last.
    fn trip(home: &Household) -> (String, [i64; 3]) {
        let album = Uuid::now_v7();
        let photos = [("2024", 23), ("2025", 21), ("2026", 22)].map(|(year, added)| {
            let id = Uuid::now_v7();
            let mut asset = home.asset(id, false, home.anna);
            asset["createdAt"] = json!(format!("{year}-05-01T10:00:00Z"));
            let entry = json!({ "albumId": album, "assetId": id, "addedAt": format!("2026-12-{added}T10:00:00Z") });
            home.sync(&json!({ "assets": [asset], "albumAssets": [entry] }));
            home.key(id)
        });
        home.sync(&json!({ "albums": [{ "id": album, "name": "Trip", "createdAt": "2026-12-20T10:00:00Z" }] }));
        (album.to_string(), photos)
    }

    fn shown(home: &Household, album: &str) -> Vec<i64> {
        let rows = home.store.timeline(&Scope::Album(album.to_owned()), LibraryFilter::All, 0).expect("album");
        rows.into_iter().map(|row| row.key).collect()
    }

    #[test]
    fn an_album_goes_by_the_order_chosen_for_it_alone() {
        let home = Household::new();
        let ((album, [first, second, third]), (other, others)) = (trip(&home), trip(&home));
        let set = |order| home.store.set_album_order(&album, order).expect("order");

        assert_eq!(shown(&home, &album), [first, second, third], "the oldest first until something is chosen");
        set(AlbumOrder::Newest);
        assert_eq!(shown(&home, &album), [third, second, first]);
        set(AlbumOrder::Added);
        assert_eq!(home.store.album_order(&album).expect("order"), AlbumOrder::Added);
        assert_eq!(shown(&home, &album), [first, third, second]);
        assert_eq!(shown(&home, &other), others);

        home.store.clear().expect("clear");
        assert_eq!(home.store.album_order(&album).expect("order"), AlbumOrder::Oldest, "nothing of another account");
    }

    fn names(home: &Household) -> Vec<(String, u32)> {
        home.store.albums().expect("albums").into_iter().map(|album| (album.name, album.count)).collect()
    }

    fn named(names: &[(&str, u32)]) -> Vec<(String, u32)> {
        names.iter().map(|(name, count)| ((*name).to_owned(), *count)).collect()
    }

    #[test]
    fn an_album_made_here_can_be_filled_renamed_and_deleted_before_the_server_has_it() {
        let home = Household::new();
        let (album, (id, key)) = (Uuid::now_v7().to_string(), home.add(false, home.anna));
        let queue = |change| home.store.enqueue(&[change]).expect("enqueue");
        queue(Change::CreateAlbum { album: album.clone(), name: "Trip".to_owned() });
        assert_eq!(names(&home), named(&[("Trip", 0)]));

        queue(Change::AddToAlbum { album: album.clone(), ids: vec![id.to_string()] });
        queue(Change::RenameAlbum { album: album.clone(), name: "Lake".to_owned() });
        home.sync(&json!({}));
        assert_eq!((names(&home), shown(&home, &album)), (named(&[("Lake", 1)]), vec![key]));

        queue(Change::DeleteAlbum { album });
        assert_eq!(names(&home), []);
    }

    #[test]
    fn an_album_made_here_becomes_the_one_of_the_server() {
        let home = Household::new();
        let album = Uuid::now_v7();
        home.store
            .enqueue(&[Change::CreateAlbum { album: album.to_string(), name: "Trip".to_owned() }])
            .expect("enqueue");
        home.send();
        assert_eq!(names(&home), named(&[("Trip", 0)]), "until a refresh brings it");
        let made = json!({ "albums": [{ "id": album, "name": "Trip", "createdAt": "2026-12-20T10:00:00Z" }] });
        home.sync(&made);
        assert_eq!(names(&home), named(&[("Trip", 0)]));
        home.sync(&json!({ "tombstones": [{ "kind": "album", "id": album }] }));
        assert_eq!(names(&home), [], "deleted elsewhere, it does not stay for having been made here");
    }

    #[test]
    fn a_refused_album_takes_along_what_was_done_to_it() {
        let home = Household::new();
        let (other, _) = trip(&home);
        let (album, (id, key)) = (Uuid::now_v7().to_string(), home.add(false, home.anna));
        let ids = vec![id.to_string()];
        let changes = [
            Change::CreateAlbum { album: album.clone(), name: "Lake".to_owned() },
            Change::AddToAlbum { album: album.clone(), ids: ids.clone() },
            Change::AddToAlbum { album: other.clone(), ids },
            Change::RenameAlbum { album: album.clone(), name: "Sea".to_owned() },
        ];
        home.store.enqueue(&changes).expect("enqueue");

        home.refuse();
        assert_eq!(names(&home), named(&[("Trip", 4)]));
        assert_eq!(shown(&home, &album), Vec::<i64>::new());
        assert_eq!((home.store.pending_changes().expect("pending"), shown(&home, &other).len()), (1, 4));
        assert!(shown(&home, &other).contains(&key));
    }

    #[test]
    fn a_refused_name_or_deletion_leaves_the_album_as_the_server_has_it() {
        let home = Household::new();
        let (album, _) = trip(&home);
        for change in [
            Change::RenameAlbum { album: album.clone(), name: "Lake".to_owned() },
            Change::DeleteAlbum { album: album.clone() },
        ] {
            home.store.enqueue(&[change]).expect("enqueue");
            assert_ne!(names(&home), named(&[("Trip", 3)]));
            home.refuse();
            assert_eq!(names(&home), named(&[("Trip", 3)]));
        }
    }

    #[test]
    fn what_is_on_its_way_into_an_album_was_added_last() {
        let home = Household::new();
        let (album, [first, second, third]) = trip(&home);
        home.store.set_album_order(&album, AlbumOrder::Added).expect("order");
        let (id, new) = home.add(false, home.anna);
        home.store.enqueue(&[Change::AddToAlbum { album: album.clone(), ids: vec![id.to_string()] }]).expect("add");

        assert_eq!(shown(&home, &album), [new, first, third, second]);
        assert_eq!(home.store.albums().expect("albums")[0].cover, Some(new));
    }
}
