use std::sync::Arc;

use elea_protocol::{Album, AlbumRule};
use jiff::civil::{Date, date};
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde_json::json;
use uuid::Uuid;

use super::{Counts, Smart, Summary, smart};
use crate::db::album_access::source;
use crate::db::album_rules::Selection;
use crate::db::timeline::{MONTH_ORDER, PLACED, local_time};
use crate::db::{albums, uuid};
use crate::error::Error;
use crate::testing::{Session, TestApp};

/// What `counts` says of a smart album of the last ten days on `today`.
async fn counted(app: &TestApp, counts: &Arc<Counts>, owner: Uuid, today: Date) -> u32 {
    let counts = Arc::clone(counts);
    let rule: AlbumRule = serde_json::from_value(json!({
        "version": 1, "scope": "all", "time": { "type": "last", "count": 10, "unit": "days" },
    }))
    .expect("a rule");
    let count = move |conn: &Connection| {
        let album = Smart { album: Uuid::nil(), owner, selection: Selection::on(conn, owner, rule, today)? };
        Ok::<_, Error>(smart(conn, owner, &[album], today, &counts, false)?[&Uuid::nil()].count)
    };
    app.store().read(count).await.expect("a count")
}

#[tokio::test]
async fn a_count_holds_until_something_changes_or_the_day_does() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (owner, counts) = (anna.id.parse().expect("an id"), Arc::default());
    let photo = |tx: &Transaction<'_>| {
        Ok::<_, Error>(tx.execute_batch(
            "INSERT INTO blobs (sha256, size, created_at) VALUES (hex(zeroblob(32)), 1, 0);
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, \
               captured_local, captured_nanos, capture_source) \
               SELECT id, id, owner_id, 'image', 0, 0, 1, unixepoch('2024-05-01'), 0, 'local' FROM libraries;
             INSERT INTO resources (id, asset_id, role, blob_sha256, created_at) \
               SELECT 'r', id, 'photo', hex(zeroblob(32)), 0 FROM assets;
             UPDATE assets SET primary_resource_id = 'r';",
        )?)
    };
    app.store().write(photo).await.expect("a photo");
    let on = |day| counted(&app, &counts, owner, day);

    assert_eq!(on(date(2024, 5, 5)).await, 1);
    app.sql("UPDATE assets SET archived = 1", []).await;
    assert_eq!(on(date(2024, 5, 5)).await, 1, "nothing said that anything changed, so nothing was counted");
    assert_eq!(on(date(2024, 5, 6)).await, 0, "a new day");
    app.sql("UPDATE assets SET archived = 0", []).await;
    app.sql("UPDATE sequence SET value = value + 1", []).await;
    assert_eq!(on(date(2024, 5, 6)).await, 1);
}

/// What the album itself shows `user`, looked up for it alone.
fn looked_up(conn: &Connection, user: Uuid, album: &Album) -> rusqlite::Result<Summary> {
    let shown = source(conn, user, album.id)?;
    let (count, newest) =
        conn.query_row(&format!("SELECT count(*), max({PLACED}) FROM {}", shown.from), &*shown.params, |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    let order = if album.smart { MONTH_ORDER } else { "e.added_at DESC, e.asset_id DESC" };
    let cover = conn
        .query_row(&format!("SELECT a.id FROM {} ORDER BY {order} LIMIT 1", shown.from), &*shown.params, |row| {
            uuid(row, 0)
        })
        .optional()?;
    Ok(Summary { count, newest, cover })
}

/// Checks that the list says of each album what the album itself shows, and how many the list has that show something.
pub(crate) async fn agrees(app: &TestApp, session: &Session) -> usize {
    let user: Uuid = session.id.parse().expect("an id");
    let compare = move |conn: &Connection| {
        let list = albums::list(conn, user, &Counts::default(), false)?;
        for album in &list {
            let expected = looked_up(conn, user, album)?;
            let newest = expected.newest.map(local_time).transpose()?;
            assert_eq!(
                (album.counted, album.asset_count, album.newest_local, album.cover_asset_id),
                (true, expected.count, newest, expected.cover),
                "{}",
                album.name
            );
        }
        Ok::<_, Error>(list.iter().filter(|album| album.asset_count > 0).count())
    };
    app.store().read(compare).await.expect("a list")
}
