//! Forgetting what is kept only for a while: applied commands after 30 days, tombstones of sync after 90.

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
        .store()
        .write(move |tx| {
            db::commands::prune(tx, now - COMMAND_DAYS * DAY)?;
            db::sync::prune(tx, now - TOMBSTONE_DAYS * DAY)?;
            Ok::<_, Error>(())
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{COMMAND_DAYS, DAY, TOMBSTONE_DAYS, run};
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
}
