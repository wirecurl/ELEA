//! Forgetting what is kept only for a while: applied commands after 30 days, tombstones of sync after 90, notices once
//! the trash period passed after they were seen.

use super::JobError;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

/// How long a retry of a command is recognised.
const COMMAND_DAYS: i64 = 30;
/// How long a client may stay away and still sync on from its cursor.
const TOMBSTONE_DAYS: i64 = 90;
const DAY: i64 = 24 * 60 * 60;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let now = db::now();
    state
        .change(move |tx| {
            db::commands::prune(tx, now - COMMAND_DAYS * DAY)?;
            db::sync::prune(tx, now - TOMBSTONE_DAYS * DAY)?;
            db::notices::prune(tx, now)?;
            Ok::<_, Error>(())
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use serde_json::json;

    use super::{COMMAND_DAYS, DAY, TOMBSTONE_DAYS, run};
    use crate::api::{command, notices, shared_assets, shared_with};
    use crate::db;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn forgets_commands_older_than_thirty_days() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let now = db::now();
        for (id, applied_at) in [("old", now - COMMAND_DAYS * DAY - 1), ("recent", now - COMMAND_DAYS * DAY + 60)] {
            app.sql(
                "INSERT INTO commands (id, user_id, kind, payload_sha256, result, applied_at) VALUES (?1, ?2, 'k', 'h', '{}', ?3)",
                (id, anna.id.clone(), applied_at),
            )
            .await;
        }

        run(app.state()).await.expect("prune");

        assert_eq!(app.query_text("SELECT group_concat(id) FROM commands").await, "recent");
    }

    #[tokio::test]
    async fn forgets_tombstones_older_than_ninety_days_and_moves_the_horizon_past_them() {
        let app = TestApp::new();
        let now = db::now();
        for (seq, created_at) in [(7, now - TOMBSTONE_DAYS * DAY - 1), (9, now - TOMBSTONE_DAYS * DAY + 60)] {
            app.sql(
                "INSERT INTO asset_departures (asset_id, library_id, seq, created_at) VALUES ('a', 'l', ?1, ?2)",
                (seq, created_at),
            )
            .await;
            app.sql(
                "INSERT INTO album_departures (album_id, asset_id, user_id, seq, created_at) VALUES ('a', 'b', 'u', ?1, ?2)",
                (seq - 1, created_at),
            )
            .await;
        }

        run(app.state()).await.expect("prune");

        assert_eq!(app.query_text("SELECT group_concat(seq) FROM asset_departures").await, "9");
        assert_eq!(app.query_text("SELECT group_concat(seq) FROM album_departures").await, "8");
        assert_eq!(app.query_i64("SELECT seq FROM sync_horizon", []).await, 7);
    }

    #[tokio::test]
    async fn forgets_notices_seen_or_resolved_longer_than_the_trash_period_ago_and_keeps_open_ones() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        app.sql("UPDATE settings SET trash_days = 10", []).await;
        let annas = shared_assets(&app, &anna, 4).await;
        for &asset in &annas {
            let trashed = command(&app, &ben, &json!({ "type": "trash", "assetIds": [asset] })).await;
            assert_eq!(trashed.status, StatusCode::OK);
        }
        let restored = command(&app, &ben, &json!({ "type": "restore", "assetIds": [annas[1]] })).await;
        assert_eq!(restored.status, StatusCode::OK);
        let page = notices(&app, &anna).await;
        let id = |index: usize| page["notices"][index]["id"].as_str().expect("an id").to_owned();
        // Newest first: the notices of the fourth, third, second (restored) and first asset.
        let (open, seen_lately, resolved, seen_long_ago) = (id(0), id(1), id(2), id(3));
        let long_ago = db::now() - 10 * DAY - 60;
        app.sql("UPDATE trash_notices SET created_at = ?1", [long_ago]).await;
        app.sql("UPDATE trash_notices SET seen_at = ?1 WHERE id = ?2", (long_ago, seen_long_ago)).await;
        app.sql("UPDATE trash_notices SET seen_at = ?1 WHERE id = ?2", (db::now() - 9 * DAY, seen_lately.clone()))
            .await;
        let before = app.latest(&anna).await;

        run(app.state()).await.expect("prune");

        let kept = app.query_text("SELECT group_concat(id) FROM (SELECT id FROM trash_notices ORDER BY id DESC)").await;
        assert_eq!(kept, format!("{open},{seen_lately}"), "{resolved} was resolved long ago");
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notice_assets", []).await, 2);
        assert!(app.latest(&anna).await > before, "anna's clients hear of it");
        let seq = app.query_i64("SELECT value FROM sequence", []).await;
        run(app.state()).await.expect("prune again");
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, seq, "nothing left to prune moves nothing");
    }
}
