use axum::extract::State;
use elea_protocol::{ErrorBody, StorageReport, StorageVolume};

use crate::auth::Admin;
use crate::error::Error;
use crate::state::AppState;
use crate::usage;

#[utoipa::path(
    get,
    path = "/api/admin/storage",
    operation_id = "show_storage",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The free space on the server's disks and what its files take up; `usage` is empty while that is measured for the first time, and up to 10 minutes old later", body = StorageReport),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(State(state): State<AppState>, _: Admin) -> Result<axum::Json<StorageReport>, Error> {
    let volumes = state.space().volumes().await;
    let volumes = volumes.into_iter().map(|volume| StorageVolume {
        data: volume.database,
        originals: volume.originals,
        derived: volume.derived,
        total: volume.room.total,
        free: volume.room.free,
        reserve: volume.reserve,
        level: volume.level(),
    });
    Ok(axum::Json(StorageReport {
        volumes: volumes.collect(),
        originals_away: !state.storage().reach().is_here(),
        usage: usage::latest(&state),
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

    const GIB: u64 = 1 << 30;

    async fn storage(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/admin/storage").session(session).empty()).await
    }

    /// The usage once it is measured.
    async fn usage(app: &TestApp, admin: &Session) -> Value {
        loop {
            let usage = storage(app, admin).await.json()["usage"].take();
            if !usage.is_null() {
                return usage;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn tells_how_full_the_disk_is_and_what_stopped() {
        let free = Arc::new(AtomicU64::new(500 * GIB));
        let app = TestApp::with_free_space(Arc::clone(&free));
        let admin = app.sign_up("admin", true).await;
        let volume = async || storage(&app, &admin).await.json()["volumes"].clone();

        let roomy = volume().await;
        assert_eq!(roomy.as_array().map(Vec::len), Some(1), "both directories share it");
        let roomy = &roomy[0];
        assert_eq!(
            (&roomy["data"], &roomy["derived"], &roomy["level"]),
            (&json!(true), &json!(true), &json!("enough"))
        );
        assert_eq!((&roomy["total"], &roomy["free"]), (&json!(1000 * GIB), &json!(500 * GIB)));
        assert!(roomy["reserve"].as_u64().is_some_and(|reserve| reserve > 2 * GIB));

        for (left, level) in [(20 * GIB, "low"), (4 * GIB, "derivedWaits"), (GIB, "full")] {
            free.store(left, Ordering::SeqCst);
            assert_eq!(volume().await[0]["level"], level);
        }
    }

    #[tokio::test]
    async fn adds_up_what_the_files_take_by_what_they_are() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let photo = fixtures::picture(dir.path(), "a.jpg", 1);
        app.upload(&admin, "photo", &photo).await;
        let config = app.state().config();
        let derived = app.state().derived();
        let asset = derived.asset_dir(uuid::Uuid::now_v7());
        for (path, size) in [
            (asset.join("thumbnail.jpg"), 10),
            (asset.join("preview.jpg"), 20),
            (derived.unedited_dir().join("full.jpg"), 5),
            (asset.join("transcode-ab.mp4"), 37),
            (derived.bare_dir().join("bare.mp4"), 2),
            (derived.trimmed_dir().join("part.mp4"), 1),
            (derived.all_faces_dir().join("ab/face.jpg"), 80),
            (derived.map_tiles_dir().join("1/1/1.png"), 160),
            (derived.models_dir().join("model.onnx"), 320),
            // Unfinished work is none of it.
            (derived.tmp_dir().join("a1B2c3/preview.jpg"), 2560),
            (config.data_dir.join("uploads/part"), 640),
            (config.data_dir.join("snapshots/elea-20261222T030000Z.sqlite"), 1280),
        ] {
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("directory");
            std::fs::write(path, vec![0; size]).expect("file");
        }

        let usage = usage(&app, &admin).await;

        let of = |part: &str| usage[part].as_u64().expect("a size");
        assert_eq!(of("originals"), std::fs::metadata(&photo).expect("photo").len());
        let parts = ["thumbnails", "transcodes", "faces", "mapTiles", "models", "uploads", "snapshots"];
        assert_eq!(parts.map(of), [35, 40, 80, 160, 320, 640, 1280]);
        assert!(of("database") > 0);
        assert!(usage["measuredAt"].is_string());
    }

    #[tokio::test]
    async fn only_admins_see_it() {
        let app = TestApp::new();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        let refused = storage(&app, &anna).await;

        assert_eq!((refused.status, refused.error()), (StatusCode::FORBIDDEN, "forbidden".to_owned()));
        let anonymous = app.send(request(Method::GET, "/api/admin/storage").empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }
}
