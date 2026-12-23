//! The files the user deleted for good, which their devices do not back up again.

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{DeletedFiles, ErrorBody};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/me/deleted-files",
    operation_id = "show_deleted_files",
    tag = "account",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "How many files the user deleted for good, which their devices do not back up again", body = DeletedFiles),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn show(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<DeletedFiles>, Error> {
    let count = state.store().read(move |conn| Ok::<_, Error>(db::deleted_files::count(conn, auth.user)?)).await?;
    Ok(axum::Json(DeletedFiles { count }))
}

#[utoipa::path(
    delete,
    path = "/api/me/deleted-files",
    operation_id = "forget_deleted_files",
    tag = "account",
    security(("session" = []), ("device" = [])),
    responses(
        (status = NO_CONTENT, description = "Forgotten; devices that still have these files back them up again"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
pub(super) async fn forget(State(state): State<AppState>, auth: Auth) -> Result<StatusCode, Error> {
    let now = db::now();
    state.store().write(move |tx| Ok::<_, Error>(db::deleted_files::forget_all(tx, auth.user, now)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::{command, shared_with};
    use crate::testing::{Session, TestApp, fixtures, request};

    const DAY: i64 = 24 * 60 * 60;

    /// A photo on disk and its hash.
    struct Photo {
        _dir: tempfile::TempDir,
        path: std::path::PathBuf,
        sha256: String,
    }

    fn photo(seed: u32) -> Photo {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = fixtures::picture(dir.path(), "a.jpg", seed);
        let sha256 = crate::storage::Sha256::of(&std::fs::read(&path).expect("photo")).to_string();
        Photo { _dir: dir, path, sha256 }
    }

    async fn apply(app: &TestApp, session: &Session, kind: &str, assets: &[Uuid]) {
        let response = command(app, session, &json!({ "type": kind, "assetIds": assets })).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    async fn delete(app: &TestApp, session: &Session, asset: Uuid) {
        apply(app, session, "trash", &[asset]).await;
        apply(app, session, "deletePermanently", &[asset]).await;
    }

    /// `found` and `deleted` of the photo in the upload check.
    async fn check(app: &TestApp, session: &Session, photo: &Photo) -> (Value, bool) {
        let body = json!({ "items": [{ "localId": "new", "role": "photo", "sha256": photo.sha256 }] });
        let answer = app.send(request(Method::POST, "/api/uploads/check").session(session).json(&body)).await.json();
        let item = &answer["items"][0];
        (item["found"].clone(), item["deleted"].as_bool().expect("a flag"))
    }

    async fn count(app: &TestApp, session: &Session) -> Value {
        app.send(request(Method::GET, "/api/me/deleted-files").session(session).empty()).await.json()["count"].take()
    }

    #[tokio::test]
    async fn a_file_deleted_for_good_is_known_as_deleted_to_its_user_alone_until_it_is_uploaded_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let photo = photo(1);
        let asset = app.upload(&anna, "photo", &photo.path).await;

        apply(&app, &anna, "trash", &[asset]).await;
        assert_eq!(check(&app, &anna, &photo).await, (json!("sha256"), false), "the trash still holds it");
        apply(&app, &anna, "deletePermanently", &[asset]).await;

        assert_eq!(check(&app, &anna, &photo).await, (Value::Null, true));
        assert_eq!(check(&app, &ben, &photo).await, (Value::Null, false));
        assert_eq!((count(&app, &anna).await, count(&app, &ben).await), (json!(1), json!(0)));

        app.upload(&anna, "photo", &photo.path).await;
        assert_eq!(check(&app, &anna, &photo).await, (json!("sha256"), false));
        assert_eq!(count(&app, &anna).await, json!(0));
    }

    #[tokio::test]
    async fn the_trash_running_out_counts_for_who_put_it_there_and_not_for_the_contributor() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let photo = photo(1);
        let asset = app.upload(&anna, "photo", &photo.path).await;
        assert_eq!(crate::api::move_to(&app, &anna, &[asset], "shared").await.status, StatusCode::NO_CONTENT);
        apply(&app, &ben, "trash", &[asset]).await;

        app.store()
            .write(|tx| {
                Ok::<_, crate::error::Error>(crate::db::trash::purge_expired(tx, crate::db::now() + 31 * DAY, 10)?)
            })
            .await
            .expect("purge");

        assert_eq!(check(&app, &ben, &photo).await, (Value::Null, true));
        assert_eq!(check(&app, &anna, &photo).await, (Value::Null, false), "Anna decided nothing");
    }

    #[tokio::test]
    async fn an_asset_that_still_has_the_file_comes_before_the_deleted_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let photo = photo(1);
        let own = app.upload(&anna, "photo", &photo.path).await;
        let bens = app.upload(&ben, "photo", &photo.path).await;
        delete(&app, &anna, own).await;
        shared_with(&app, &ben, &[&anna]).await;

        assert_eq!(crate::api::move_to(&app, &ben, &[bens], "shared").await.status, StatusCode::NO_CONTENT);

        assert_eq!(check(&app, &anna, &photo).await, (json!("sha256"), false));
    }

    #[tokio::test]
    async fn the_user_takes_it_back_for_all_their_files_and_nobody_elses() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let photo = photo(1);
        for user in [&anna, &ben] {
            let asset = app.upload(user, "photo", &photo.path).await;
            delete(&app, user, asset).await;
        }

        let response = app.send(request(Method::DELETE, "/api/me/deleted-files").session(&anna).empty()).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert_eq!(check(&app, &anna, &photo).await, (Value::Null, false));
        assert_eq!(check(&app, &ben, &photo).await, (Value::Null, true));
        assert_eq!((count(&app, &anna).await, count(&app, &ben).await), (json!(0), json!(1)));
    }

    #[tokio::test]
    async fn deleting_and_uploading_at_once_ends_with_the_file_or_with_its_deletion() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for seed in 0..10 {
            let photo = photo(seed);
            let asset = app.upload(&anna, "photo", &photo.path).await;
            apply(&app, &anna, "trash", &[asset]).await;
            let again = request(Method::POST, "/api/uploads")
                .session(&anna)
                .header("Elea-Resource-Role", "photo")
                .body("image/jpeg", std::fs::read(&photo.path).expect("photo"));

            let assets = [asset];
            let (uploaded, ()) = tokio::join!(app.send(again), apply(&app, &anna, "deletePermanently", &assets));

            // An upload that came first found the photo in the trash, one that came second made it anew.
            let expected = match uploaded.status {
                StatusCode::OK => (Value::Null, true),
                _ => (json!("sha256"), false),
            };
            assert_eq!(check(&app, &anna, &photo).await, expected);
        }
    }

    #[tokio::test]
    async fn every_file_of_an_asset_is_recorded() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = app.upload(&anna, "photo", &photo(1).path).await;
        let edit = photo(2);
        app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)", [edit.sha256.clone()]).await;
        app.sql(
            "INSERT INTO resources (id, asset_id, role, blob_sha256, created_at) \
             VALUES ('edit', ?1, 'adjustment_data', ?2, 0)",
            [asset.to_string(), edit.sha256.clone()],
        )
        .await;

        delete(&app, &anna, asset).await;

        assert_eq!(count(&app, &anna).await, json!(2));
        assert_eq!(check(&app, &anna, &edit).await, (Value::Null, true));
    }
}
