//! What the store knows of albums.

use rusqlite::{Connection, OptionalExtension, params};

use super::{Store, lock};
use crate::error::Result;
use crate::model::AlbumOrder;

/// Orders the assets `a` of an album by their entries `m`, the one added last first. One on its way to the server has
/// no time yet.
pub(super) const ADDED_LAST_FIRST: &str = "ORDER BY m.added_at IS NOT NULL, m.added_at DESC, a.key DESC";

impl AlbumOrder {
    const ALL: [Self; 3] = [Self::Oldest, Self::Newest, Self::Added];

    fn name(self) -> &'static str {
        match self {
            Self::Oldest => "oldest",
            Self::Newest => "newest",
            Self::Added => "added",
        }
    }

    pub(super) fn clause(self) -> &'static str {
        match self {
            Self::Oldest => "ORDER BY a.taken_at + a.utc_offset, a.key",
            Self::Newest => super::BY_TIME,
            Self::Added => ADDED_LAST_FIRST,
        }
    }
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
