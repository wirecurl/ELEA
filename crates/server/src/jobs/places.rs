//! Looks up the place of the assets whose position may have changed, a batch per run, in the geocoding dataset.

use super::{Job, JobError, Priority};
use crate::db;
use crate::db::places::{Seq, Unchecked};
use crate::error::Error;
use crate::geocoding;
use crate::state::AppState;

/// How many assets one run looks up; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 200;

pub(crate) async fn run(state: &AppState) -> Result<(), JobError> {
    let dataset = geocoding::embedded();
    let batch: Vec<Unchecked> = state
        .store()
        .write(|tx| {
            db::places::use_dataset(tx, dataset.version())?;
            Ok::<_, Error>(db::places::unchecked(tx, BATCH)?)
        })
        .await?;
    let places: Vec<_> = batch
        .iter()
        .map(|unchecked| unchecked.location.and_then(|location| dataset.nearest(location.latitude, location.longitude)))
        .collect();
    let more = batch.len() == usize::try_from(BATCH)?;
    state
        .change(move |tx| {
            let mut seq = Seq::default();
            for (unchecked, place) in batch.iter().zip(&places) {
                db::places::record(tx, unchecked, place.as_ref(), &mut seq)?;
            }
            if more {
                super::enqueue(tx, &Job::FindPlaces, Priority::Backlog)?;
            } else {
                db::places::forget_unused(tx)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    if more {
        state.jobs_queued();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::http::Method;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::{BATCH, run};
    use crate::api::asset;
    use crate::db;
    use crate::error::Error;
    use crate::testing::{Session, TestApp, fixtures, request};

    const MUNICH: (f64, f64) = (48.1372, 11.5755);
    const ESSLINGEN: (f64, f64) = (48.7407, 9.3108);
    const ATLANTIC: (f64, f64) = (40.0, -40.0);

    /// An asset of `session` whose primary resource's metadata names the position.
    async fn located(app: &TestApp, session: &Session, position: Option<(f64, f64)>) -> Uuid {
        let id = asset(app, session).await;
        let metadata = match position {
            Some((latitude, longitude)) => {
                json!({ "File:MIMEType": "image/jpeg", "Composite:GPSLatitude": latitude, "Composite:GPSLongitude": longitude })
            }
            None => json!({ "File:MIMEType": "image/jpeg" }),
        };
        app.sql("UPDATE resources SET metadata = ?1 WHERE asset_id = ?2", [metadata.to_string(), id.to_string()]).await;
        id
    }

    async fn find(app: &TestApp) {
        for _ in 0..20 {
            run(app.state()).await.expect("find places");
            if app.query_i64("SELECT count(*) FROM assets WHERE place_checked = 0", []).await == 0 {
                return;
            }
        }
        panic!("the places were never all found");
    }

    async fn seq(app: &TestApp, asset: Uuid) -> i64 {
        app.query_i64("SELECT seq FROM assets WHERE id = ?1", [asset.to_string()]).await
    }

    async fn shown(app: &TestApp, session: &Session, asset: Uuid) -> Value {
        app.send(request(Method::GET, &format!("/api/assets/{asset}")).session(session).empty()).await.json()["place"]
            .clone()
    }

    async fn city(app: &TestApp, session: &Session, asset: Uuid) -> Value {
        shown(app, session, asset).await["city"].clone()
    }

    #[tokio::test]
    async fn an_uploaded_photo_gets_the_place_of_its_gps_position_through_the_api_and_sync() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let photo = fixtures::picture(dir.path(), "munich.jpg", 0);
        fixtures::tag(
            &photo,
            &["-GPSLatitude=48.1372", "-GPSLatitudeRef=N", "-GPSLongitude=11.5755", "-GPSLongitudeRef=E"],
        );

        let asset = app.upload(&anna, "photo", &photo).await;

        let queued = "SELECT count(*) FROM jobs WHERE kind = 'find_places' AND priority = 0";
        assert_eq!(app.query_i64(queued, []).await, 1);
        assert_eq!(shown(&app, &anna, asset).await, Value::Null);
        let before = seq(&app, asset).await;
        find(&app).await;

        let place = shown(&app, &anna, asset).await;
        assert_eq!(
            (&place["id"], &place["city"], &place["region"], &place["countryCode"]),
            (&json!(2_867_714), &json!("Munich"), &json!("Bavaria"), &json!("DE"))
        );
        assert_eq!(place["de"], json!({ "city": "München", "region": "Bayern" }));
        assert!((place["latitude"].as_f64().expect("latitude") - 48.137).abs() < 0.01);
        assert!(seq(&app, asset).await > before, "the place reaches sync");
        assert_eq!(*app.state().changes().borrow(), seq(&app, asset).await, "event streams wake");
        let page = app.send(request(Method::GET, "/api/sync").session(&anna).empty()).await.json();
        assert_eq!(page["assets"][0]["place"], place);
    }

    #[tokio::test]
    async fn assets_far_from_any_place_or_without_a_position_get_none_and_stay_unchanged() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (sea, nowhere) = (located(&app, &anna, Some(ATLANTIC)).await, located(&app, &anna, None).await);
        let before = (seq(&app, sea).await, seq(&app, nowhere).await);

        find(&app).await;

        assert_eq!((shown(&app, &anna, sea).await, shown(&app, &anna, nowhere).await), (Value::Null, Value::Null));
        assert_eq!((seq(&app, sea).await, seq(&app, nowhere).await), before);
        assert_eq!(app.query_i64("SELECT count(*) FROM places", []).await, 0);
    }

    #[tokio::test]
    async fn a_location_taken_over_in_a_merge_wins_over_the_metadata() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = located(&app, &anna, Some(MUNICH)).await;
        find(&app).await;
        assert_eq!(city(&app, &anna, asset).await, "Munich");

        app.sql(
            "UPDATE assets SET latitude = ?1, longitude = ?2, location_fixed = 1, place_checked = 0 WHERE id = ?3",
            (ESSLINGEN.0, ESSLINGEN.1, asset.to_string()),
        )
        .await;
        find(&app).await;

        assert_eq!(city(&app, &anna, asset).await, "Esslingen");
        assert_eq!(app.query_i64("SELECT count(*) FROM places", []).await, 1, "Munich is no longer used");
    }

    #[tokio::test]
    async fn another_dataset_looks_every_asset_up_again_and_renames_its_places() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = located(&app, &anna, Some(MUNICH)).await;
        find(&app).await;
        app.sql("UPDATE places SET city = 'München', region = NULL, city_de = NULL, region_de = NULL", []).await;
        app.sql("UPDATE place_dataset SET version = 'GeoNames 2020-01-01'", []).await;
        let before = seq(&app, asset).await;

        find(&app).await;

        assert_eq!(city(&app, &anna, asset).await, "Munich");
        assert_eq!(shown(&app, &anna, asset).await["region"], "Bavaria");
        assert_eq!(shown(&app, &anna, asset).await["de"], json!({ "city": "München", "region": "Bayern" }));
        assert!(seq(&app, asset).await > before, "clients learn the new names");
        let version = app.query_text("SELECT version FROM place_dataset").await;
        assert_eq!(version, crate::geocoding::embedded().version());
    }

    #[tokio::test]
    async fn looking_up_again_keeps_the_location_a_user_set_and_leaves_places_with_the_same_names_alone() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (moved, still) = (located(&app, &anna, Some(ATLANTIC)).await, located(&app, &anna, Some(MUNICH)).await);
        app.sql(
            "UPDATE assets SET latitude = ?1, longitude = ?2, location_fixed = 1 WHERE id = ?3",
            (ESSLINGEN.0, ESSLINGEN.1, moved.to_string()),
        )
        .await;
        find(&app).await;
        let of = |asset: Uuid| {
            let (app, anna) = (&app, &anna);
            async move { app.send(request(Method::GET, &format!("/api/assets/{asset}")).session(anna).empty()).await.json() }
        };
        let before = (of(moved).await, of(still).await, seq(&app, moved).await, seq(&app, still).await);
        assert_eq!(before.0["location"]["latitude"], ESSLINGEN.0);
        assert_ne!(before.0["locationCorrection"], Value::Null);

        app.sql("UPDATE place_dataset SET version = NULL", []).await;
        find(&app).await;

        assert_eq!((of(moved).await, of(still).await, seq(&app, moved).await, seq(&app, still).await), before);
    }

    #[tokio::test]
    async fn a_position_that_changes_while_it_is_looked_up_is_looked_up_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = located(&app, &anna, Some(MUNICH)).await;
        let batch =
            app.store().read(|conn| Ok::<_, Error>(db::places::unchecked(conn, BATCH)?)).await.expect("unchecked");
        app.sql(
            "UPDATE assets SET latitude = ?1, longitude = ?2, location_fixed = 1 WHERE id = ?3",
            (ESSLINGEN.0, ESSLINGEN.1, asset.to_string()),
        )
        .await;

        let munich = crate::geocoding::embedded().nearest(MUNICH.0, MUNICH.1);
        app.store()
            .write(move |tx| {
                let mut seq = db::places::Seq::default();
                Ok::<_, Error>(db::places::record(tx, &batch[0], munich.as_ref(), &mut seq)?)
            })
            .await
            .expect("recorded");

        assert_eq!(shown(&app, &anna, asset).await, Value::Null);
        assert_eq!(app.query_i64("SELECT place_checked FROM assets", []).await, 0);
        find(&app).await;
        assert_eq!(city(&app, &anna, asset).await, "Esslingen");
    }

    #[tokio::test]
    async fn only_a_new_primary_resource_looks_the_place_up_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = located(&app, &anna, Some(MUNICH)).await;
        find(&app).await;
        let refresh = || app.store().write(move |tx| Ok::<_, Error>(db::assets::refresh(tx, asset).map(drop)?));
        let unchecked = "SELECT count(*) FROM assets WHERE place_checked = 0";
        app.sql(
            "INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 3, 0), (?2, 3, 0)",
            ["b".repeat(64), "c".repeat(64)],
        )
        .await;

        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, created_at) \
             VALUES (?1, ?2, ?3, 'adjustment_data', 0)",
            [Uuid::now_v7().to_string(), asset.to_string(), "b".repeat(64)],
        )
        .await;
        refresh().await.expect("refreshed");
        assert_eq!(app.query_i64(unchecked, []).await, 0, "the primary resource stays");

        app.sql("UPDATE resources SET camera_raw = 1 WHERE role = 'photo'", []).await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at) \
             VALUES (?1, ?2, ?3, 'photo', '{}', 1, 'image', 0)",
            [Uuid::now_v7().to_string(), asset.to_string(), "c".repeat(64)],
        )
        .await;
        refresh().await.expect("refreshed");
        assert_eq!(app.query_i64(unchecked, []).await, 1, "the processed photo comes before the RAW");
        find(&app).await;
        assert_eq!(shown(&app, &anna, asset).await, Value::Null, "the new primary names no position");
    }

    #[tokio::test]
    async fn a_full_batch_queues_the_next_run_newest_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut assets = Vec::new();
        for _ in 0..=BATCH {
            assets.push(located(&app, &anna, Some(MUNICH)).await);
        }

        run(app.state()).await.expect("find places");

        let queued = "SELECT count(*) FROM jobs WHERE kind = 'find_places' AND priority = 10";
        assert_eq!(app.query_i64(queued, []).await, 1);
        let left = app.query_text("SELECT id FROM assets WHERE place_checked = 0").await;
        assert_eq!(left, assets[0].to_string(), "the oldest waits");
        run(app.state()).await.expect("find places");
        assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE place_checked = 0", []).await, 0);
    }
}
