use axum::extract::State;
use elea_protocol::{ErrorBody, TimelineAsset};
use uuid::Uuid;

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Path;
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "nearby_photos",
    path = "/api/assets/{id}/nearby",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The photo")),
    responses(
        (status = OK, description = "The photo and up to 11 of the same subject taken around it, in the order they were taken: of the same library and contributor, at most 30 seconds from one to the next, and those of its stack. Only the asset itself when there are none, or for a video", body = [TimelineAsset]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`, for one in the trash as well", body = ErrorBody),
    )
)]
pub(super) async fn nearby(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Vec<TimelineAsset>>, Error> {
    let photos = state.store().read(move |conn| Ok::<_, Error>(db::nearby::nearby(conn, auth.user, id)?)).await?;
    photos.map(axum::Json).ok_or_else(|| Error::not_found("asset_not_found"))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;
    use uuid::Uuid;

    use crate::api::album_members::tests::share;
    use crate::api::albums::tests::create;
    use crate::api::libraries::tests::leave;
    use crate::api::timeline::tests::{MAY, add, ids_in, set, stack};
    use crate::api::{command, shared_with};
    use crate::testing::{Session, TestApp, request};

    /// Of a fingerprint of zeros, one that differs in so many bits.
    fn differing(bits: u32) -> i64 {
        i64::from_be_bytes((u64::MAX >> (64 - bits)).to_be_bytes())
    }
    const LIKE: Option<i64> = Some(0);

    async fn look(app: &TestApp, asset: Uuid, phash: Option<i64>) {
        app.sql("UPDATE assets SET phash = ?1 WHERE id = ?2", (phash, asset.to_string())).await;
    }

    /// Adds a photo per second after [`MAY`] and fingerprint to the library.
    async fn series(app: &TestApp, by: &Session, library: &str, photos: &[(i64, Option<i64>)]) -> Vec<Uuid> {
        let mut added = Vec::new();
        for (blob, &(second, phash)) in (1..).zip(photos) {
            let asset = add(app, by, library, blob, Some(MAY + second)).await;
            look(app, asset, phash).await;
            added.push(asset);
        }
        added
    }

    async fn nearby(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Uuid> {
        ids_in(app, session, &format!("/api/assets/{asset}/nearby")).await
    }

    async fn status(app: &TestApp, session: &Session, asset: Uuid) -> (StatusCode, String) {
        let response =
            app.send(request(Method::GET, &format!("/api/assets/{asset}/nearby")).session(session).empty()).await;
        (response.status, response.error())
    }

    fn not_found() -> (StatusCode, String) {
        (StatusCode::NOT_FOUND, "asset_not_found".to_owned())
    }

    #[tokio::test]
    async fn goes_on_while_the_next_photo_was_taken_within_30_seconds() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photos = series(
            &app,
            &anna,
            "personal",
            &[(-61, LIKE), (-30, LIKE), (0, LIKE), (30, LIKE), (60, LIKE), (91, LIKE), (100, LIKE)],
        )
        .await;

        assert_eq!(nearby(&app, &anna, photos[2]).await, photos[1..5]);
        assert_eq!(nearby(&app, &anna, photos[0]).await, photos[..1], "alone");
        assert_eq!(nearby(&app, &anna, photos[6]).await, photos[5..]);
    }

    #[tokio::test]
    async fn measures_the_time_between_photos_to_less_than_a_second() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        // Before 1970, where seconds count towards zero.
        let mut photos = Vec::new();
        for (blob, second) in [(1, -130), (2, -100), (3, -70), (4, -70)] {
            photos.push(add(&app, &anna, "personal", blob, Some(second)).await);
        }
        app.sql("UPDATE assets SET phash = 0", []).await;
        let nanos = "UPDATE assets SET captured_nanos = 400000000 WHERE id = ?1";
        set(&app, nanos, photos[1]).await;
        set(&app, nanos, photos[2]).await;
        set(&app, "UPDATE assets SET captured_nanos = 500000000 WHERE id = ?1", photos[3]).await;

        assert_eq!(
            nearby(&app, &anna, photos[1]).await,
            photos[1..],
            "30.4 seconds before is too long, 30.0 after is not"
        );
        assert_eq!(
            nearby(&app, &anna, photos[3]).await,
            photos[1..],
            "the last in its second reaches back over the other"
        );
        assert_eq!(nearby(&app, &anna, photos[0]).await, photos[..1]);
    }

    #[tokio::test]
    async fn goes_on_through_a_second_whose_photos_come_in_any_order() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let taken = [(-30, 9), (-30, 0), (0, 5), (30, 9), (30, 2)];
        let photos = series(&app, &anna, "personal", &taken.map(|(second, _)| (second, LIKE))).await;
        for (photo, (_, tenths)) in photos.iter().zip(taken) {
            app.sql("UPDATE assets SET captured_nanos = ?1 * 100000000 WHERE id = ?2", (tenths, photo.to_string()))
                .await;
        }

        let in_time = [1, 0, 2, 4, 3].map(|index| photos[index]);
        assert_eq!(
            nearby(&app, &anna, photos[2]).await,
            in_time,
            "the outer ones are too far from it, not from the inner"
        );
    }

    #[tokio::test]
    async fn leaves_out_what_looks_different_unless_it_was_taken_at_nearly_the_same_moment() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photos = series(
            &app,
            &anna,
            "personal",
            &[
                (0, LIKE),
                (3, Some(differing(64))),
                (4, Some(differing(21))),
                (5, Some(differing(20))),
                (6, None),
                (30, LIKE),
            ],
        )
        .await;

        assert_eq!(nearby(&app, &anna, photos[0]).await, [photos[0], photos[1], photos[3], photos[5]]);
        assert_eq!(nearby(&app, &anna, photos[4]).await, photos[1..5], "without a fingerprint only the time tells");
    }

    #[tokio::test]
    async fn takes_all_of_a_stack_whenever_they_were_taken_and_whatever_they_look_like() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photos =
            series(&app, &anna, "personal", &[(0, LIKE), (1, LIKE), (500, Some(differing(40))), (501, LIKE)]).await;
        let undated = add(&app, &anna, "personal", 9, None).await;
        stack(&app, &[photos[0], photos[2], undated], photos[0]).await;

        assert_eq!(nearby(&app, &anna, photos[0]).await, [photos[0], photos[1], photos[2], undated]);
        assert_eq!(
            nearby(&app, &anna, undated).await,
            [photos[0], photos[2], undated],
            "without a time only the stack tells"
        );
        set(&app, "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", photos[2]).await;
        assert_eq!(nearby(&app, &anna, photos[0]).await, [photos[0], photos[1], undated]);
    }

    #[tokio::test]
    async fn takes_the_12_nearest_in_time() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let times: Vec<_> = (0..40).map(|index| (index * 5, LIKE)).collect();
        let photos = series(&app, &anna, "personal", &times).await;

        assert_eq!(nearby(&app, &anna, photos[0]).await, photos[..12]);
        assert_eq!(nearby(&app, &anna, photos[39]).await, photos[28..]);
        let middle = nearby(&app, &anna, photos[20]).await;
        assert_eq!(middle.len(), 12);
        assert_eq!(middle[1..11], photos[15..25][..10], "as many before as after");
    }

    #[tokio::test]
    async fn takes_the_nearest_of_a_burst_within_one_second() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photos = series(&app, &anna, "personal", &[(0, LIKE); 20]).await;
        // The index has them the other way round.
        for (index, photo) in (0_i64..).zip(&photos) {
            app.sql(
                "UPDATE assets SET captured_nanos = ?1 WHERE id = ?2",
                ((19 - index) * 50_000_000, photo.to_string()),
            )
            .await;
        }

        let mut nearest = photos[8..].to_vec();
        nearest.reverse();
        assert_eq!(nearby(&app, &anna, photos[19]).await, nearest);
    }

    #[tokio::test]
    async fn looks_at_no_more_than_500_assets_in_either_direction() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photo = add(&app, &anna, "personal", 1, Some(MAY)).await;
        look(&app, photo, LIKE).await;
        // A timelapse that soon shows something else, and at its end the same again.
        app.sql(
            "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 600) \
             INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, captured_offset, \
               capture_source, camera_photo, created_at, seq, primary_resource_id, phash) \
             SELECT printf('00000000-0000-7000-8000-%012d', i), library_id, contributor_id, kind, captured_local + i * 5, 0, 7200, 'offset', 1, 0, 1, \
               primary_resource_id, CASE WHEN i IN (400, 600) THEN 0 ELSE -1 END FROM assets, n",
            [],
        )
        .await;

        assert_eq!(nearby(&app, &anna, photo).await, [photo, Uuid::from_u128(0x7000_8000_0000_0000_0400)]);
    }

    #[tokio::test]
    async fn neither_shows_nor_counts_on_what_the_timeline_leaves_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let times: Vec<_> = (0..5).map(|index| (index * 20, LIKE)).collect();
        for gone in [
            "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1",
            "UPDATE assets SET primary_resource_id = NULL WHERE id = ?1",
            "UPDATE assets SET kind = 'video' WHERE id = ?1",
            "UPDATE assets SET archived = 1 WHERE id = ?1",
            "UPDATE assets SET guest_name = 'Cleo' WHERE id = ?1",
            "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) \
             SELECT contributor_id, id, 'c', 0, 1 FROM assets WHERE id = ?1",
        ] {
            app.sql("DELETE FROM hidden_assets", []).await;
            app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id", []).await;
            let photos = series(&app, &anna, "personal", &times).await;
            set(&app, gone, photos[3]).await;

            assert_eq!(nearby(&app, &anna, photos[1]).await, photos[..3], "{gone}: 40 seconds without it");
        }
    }

    #[tokio::test]
    async fn stays_in_the_archive_for_an_archived_photo() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photos = series(&app, &anna, "personal", &[(0, LIKE), (1, LIKE), (2, LIKE)]).await;
        for photo in [photos[0], photos[2]] {
            set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", photo).await;
        }

        assert_eq!(nearby(&app, &anna, photos[0]).await, [photos[0], photos[2]]);
        assert_eq!(nearby(&app, &anna, photos[1]).await, [photos[1]]);
    }

    #[tokio::test]
    async fn a_video_has_none_and_nothing_is_there_of_what_is_in_the_trash() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photos = series(&app, &anna, "personal", &[(0, LIKE), (1, LIKE), (2, LIKE)]).await;
        set(&app, "UPDATE assets SET kind = 'video' WHERE id = ?1", photos[0]).await;
        set(&app, "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", photos[1]).await;

        assert_eq!(nearby(&app, &anna, photos[0]).await, photos[..1]);
        assert_eq!(status(&app, &anna, photos[1]).await, not_found());
    }

    #[tokio::test]
    async fn stays_with_the_library_and_who_took_them() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let own = series(&app, &anna, "personal", &[(0, LIKE), (1, LIKE)]).await;
        // The first is the same file as the first of her own, which the timeline of both libraries shows once.
        let shared = series(&app, &anna, "shared", &[(0, LIKE), (1, LIKE)]).await;
        let bens = series(&app, &ben, "shared", &[(0, LIKE), (2, LIKE)]).await;
        let private = series(&app, &ben, "personal", &[(0, LIKE), (1, LIKE)]).await;

        for (session, near) in
            [(&anna, own.clone()), (&anna, shared.clone()), (&ben, shared), (&anna, bens), (&ben, private.clone())]
        {
            for &photo in &near {
                assert_eq!(nearby(&app, session, photo).await, near);
            }
        }
        assert_eq!(status(&app, &ben, own[0]).await, not_found());
        assert_eq!(status(&app, &anna, private[0]).await, not_found());
        assert_eq!(status(&app, &anna, Uuid::now_v7()).await, not_found());
    }

    #[tokio::test]
    async fn an_album_does_not_open_the_library_behind_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let photos = series(&app, &anna, "personal", &[(0, LIKE), (1, LIKE)]).await;
        let album = create(&app, &anna, "Picnic").await;
        let added = json!({ "type": "addToAlbum", "albumId": album, "assetIds": photos });
        assert_eq!(command(&app, &anna, &added).await.status, StatusCode::OK);
        share(&app, &anna, album, &ben, "viewer").await;

        assert_eq!(status(&app, &ben, photos[0]).await, not_found());
    }

    #[tokio::test]
    async fn what_somebody_hides_is_gone_for_them_alone() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let photos = series(&app, &anna, "shared", &[(0, LIKE), (1, LIKE), (2, LIKE)]).await;
        let hide = json!({ "type": "hide", "assetIds": [photos[1]] });
        assert_eq!(command(&app, &ben, &hide).await.status, StatusCode::OK);

        assert_eq!(nearby(&app, &ben, photos[0]).await, [photos[0], photos[2]]);
        assert_eq!(status(&app, &ben, photos[1]).await, not_found());
        assert_eq!(nearby(&app, &anna, photos[0]).await, photos);
    }

    #[tokio::test]
    async fn who_left_the_shared_library_sees_none_of_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let photos = series(&app, &anna, "shared", &[(0, LIKE), (1, LIKE)]).await;
        assert_eq!(nearby(&app, &ben, photos[0]).await, photos);

        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);

        assert_eq!(status(&app, &ben, photos[0]).await, not_found());
        assert_eq!(nearby(&app, &anna, photos[0]).await, photos);
    }
}
