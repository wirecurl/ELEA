//! Forgetting what is kept only for a while: applied commands after 30 days, and with them how to undo corrections and
//! what was said about people, tombstones of sync after 90, notices once the trash period passed after they were seen,
//! exports after 30, photos made without their edits, the light behind them and copied parts of videos after 7, videos
//! made for others 7 after somebody last played them, and the tables of looks that nothing uses any more.

use std::time::{Duration, SystemTime};

use super::JobError;
use crate::db;
use crate::error::Error;
use crate::export::parts;
use crate::state::AppState;

/// How long a retry of a command is recognised.
const COMMAND_DAYS: i64 = 30;
/// How long a client may stay away and still sync on from its cursor.
const TOMBSTONE_DAYS: i64 = 90;
const DAY: i64 = 24 * 60 * 60;
/// How long a photo made without its edit is kept, in full size or as a preview for editors, and the copied part of a
/// video. One made for others is kept as long after somebody last played it.
const MADE_ON_REQUEST_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let now = db::now();
    state
        .change(move |tx| {
            db::commands::prune(tx, now - COMMAND_DAYS * DAY)?;
            db::people::prune(tx, now - COMMAND_DAYS * DAY)?;
            db::sync::prune(tx, now - TOMBSTONE_DAYS * DAY)?;
            db::notices::prune(tx, now)?;
            db::luts::prune(tx)?;
            Ok::<_, Error>(())
        })
        .await?;
    parts::clean(state).await?;
    let derived = state.derived().clone();
    // One made in the future, before the clock was set back, is not old.
    let old = |made: SystemTime| made.elapsed().is_ok_and(|age| age > MADE_ON_REQUEST_FOR);
    tokio::task::spawn_blocking(move || {
        derived.remove_unedited(|_, made| old(made))?;
        derived.remove_trimmed_copies(|_, made| old(made))?;
        derived.remove_bare(|_, used| old(used))
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::time::{Duration, SystemTime};

    use axum::http::StatusCode;
    use elea_media::RawProcess;
    use serde_json::json;
    use uuid::Uuid;

    use super::{COMMAND_DAYS, DAY, MADE_ON_REQUEST_FOR, TOMBSTONE_DAYS, run};
    use crate::api::{command, notices, shared_assets, shared_with};
    use crate::db;
    use crate::derived::Rendition;
    use crate::storage::Sha256;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn removes_what_was_made_on_request_after_seven_days_and_nothing_else() {
        let app = TestApp::new();
        let derived = app.state().derived();
        let photo = || derived.unedited_path(Uuid::now_v7(), Uuid::now_v7(), RawProcess::Developed);
        let preview = || derived.wide_preview_path(Uuid::now_v7(), Uuid::now_v7(), RawProcess::Developed);
        let (old, recent, ahead) = (photo(), photo(), photo());
        let (old_preview, recent_preview) = (preview(), preview());
        let light = || derived.light_path(Uuid::now_v7(), Uuid::now_v7(), RawProcess::Developed, Sha256::of(b"raw"));
        let (old_light, recent_light) = (light(), light());
        let asset = Uuid::now_v7();
        let others = [
            derived.unedited_dir().join("notes.jpg"),
            derived.bare_dir().join("notes.mp4"),
            derived.bare_dir().join(format!("{asset}_{asset}.mp4")),
            derived.unedited_dir().join(format!("{asset}.jpg")),
            derived.unedited_dir().join(format!("{asset}_{asset}.png")),
            derived.unedited_dir().join(format!("{asset}_{asset}.jpg/inside.jpg")),
            derived.path(asset, Rendition::Preview),
            derived.edited_path(asset, asset, None),
        ];
        let now = SystemTime::now();
        let minute = Duration::from_secs(60);
        let long_ago = now - MADE_ON_REQUEST_FOR - minute;
        let lately = now - MADE_ON_REQUEST_FOR + minute;
        let part = || derived.trimmed_copy_path(Uuid::now_v7(), Uuid::now_v7(), "unknown", "mp4");
        let (old_part, recent_part) = (part(), part());
        let bare = || derived.bare_path(Uuid::now_v7(), Sha256::of(b"a video"));
        let (old_bare, recent_bare) = (bare(), bare());
        let made = [
            (&old_preview, long_ago),
            (&recent_preview, lately),
            (&old_light, long_ago),
            (&recent_light, lately),
            (&old_part, long_ago),
            (&recent_part, lately),
            (&old_bare, long_ago),
            (&recent_bare, lately),
        ];
        for (path, made) in [(&old, long_ago), (&recent, lately), (&ahead, now + 60 * minute)]
            .into_iter()
            .chain(made)
            .chain(others.iter().map(|path| (path, long_ago)))
        {
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("directory");
            File::create(path).expect("file").set_modified(made).expect("a time");
        }

        run(app.state()).await.expect("prune");

        assert_eq!([&old, &recent, &ahead].map(|path| path.exists()), [false, true, true]);
        let left = made.map(|(path, _)| path.exists());
        assert_eq!(left, [false, true, false, true, false, true, false, true]);
        assert!(others.iter().all(|path| path.exists()));
    }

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
    async fn forgets_how_to_undo_what_was_said_about_people_with_the_commands() {
        let app = TestApp::new();
        let now = db::now();
        for (id, created_at) in [("old", now - COMMAND_DAYS * DAY - 1), ("recent", now - COMMAND_DAYS * DAY + 60)] {
            app.sql(
                "INSERT INTO people_edits (id, user_id, library_id, created_at) VALUES (?1, 'u', 'l', ?2)",
                (id, created_at),
            )
            .await;
            app.sql("INSERT INTO people_edit_faces (edit_id, face_id, by_hand) VALUES (?1, 'f', 0)", [id]).await;
            app.sql("INSERT INTO people_edit_people (edit_id, person_id, hidden) VALUES (?1, 'p', 0)", [id]).await;
            app.sql("INSERT INTO people_edit_rejections VALUES (?1, 'f', 'p', 1)", [id]).await;
            app.sql("INSERT INTO people_edit_apart VALUES (?1, 'p', 'q', 1)", [id]).await;
            app.sql("INSERT INTO people_edit_places VALUES (?1, 'f', NULL, NULL, NULL, NULL, 0, 0, 1, 1)", [id]).await;
            app.sql("INSERT INTO people_edit_former_people VALUES (?1, 'f', 'p', 1)", [id]).await;
        }

        run(app.state()).await.expect("prune");

        let left = "SELECT group_concat(id) FROM (SELECT id FROM people_edits UNION ALL \
            SELECT edit_id FROM people_edit_faces UNION ALL SELECT edit_id FROM people_edit_people UNION ALL \
            SELECT edit_id FROM people_edit_rejections UNION ALL SELECT edit_id FROM people_edit_apart \
            UNION ALL SELECT edit_id FROM people_edit_places UNION ALL SELECT edit_id FROM people_edit_former_people)";
        assert_eq!(app.query_text(left).await, ["recent"; 7].join(","));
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
    async fn forgets_notices_seen_longer_than_the_trash_period_ago_and_keeps_unseen_ones() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        app.sql("UPDATE settings SET trash_days = 10", []).await;
        let annas = shared_assets(&app, &anna, 3).await;
        let long_ago = db::now() - 10 * DAY - 60;
        // Each asset starts a notice of its own once the one before is seen.
        for (&asset, seen_at) in annas.iter().zip([Some(long_ago), Some(db::now() - 9 * DAY), None]) {
            let trashed = command(&app, &ben, &json!({ "type": "trash", "assetIds": [asset] })).await;
            assert_eq!(trashed.status, StatusCode::OK);
            app.sql(
                "UPDATE trash_notices SET updated_at = ?1, seen_at = ?2 WHERE seen_at IS NULL",
                (long_ago, seen_at),
            )
            .await;
        }
        let page = notices(&app, &anna).await;
        let id = |index: usize| page["notices"][index]["id"].as_str().expect("an id").to_owned();
        let (unseen, seen_lately) = (id(0), id(1));
        let before = app.latest(&anna).await;

        run(app.state()).await.expect("prune");

        let kept = app.query_text("SELECT group_concat(id) FROM (SELECT id FROM trash_notices ORDER BY id DESC)").await;
        assert_eq!(kept, format!("{unseen},{seen_lately}"));
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notice_assets", []).await, 2);
        assert!(app.latest(&anna).await > before, "anna's clients hear of it");
        let seq = app.query_i64("SELECT value FROM sequence", []).await;
        run(app.state()).await.expect("prune again");
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, seq, "nothing left to prune moves nothing");
    }
}
