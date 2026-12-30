use std::collections::HashSet;

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{Download, DownloadRequest, ErrorBody};
use jiff::Timestamp;
use uuid::Uuid;

use crate::DISPLAY_NAME;
use crate::auth::Auth;
use crate::downloads::{self, Contents, Listing};
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::jobs::{Priority, is_coming};
use crate::state::AppState;

const MAX_ASSETS: usize = 1000;

#[utoipa::path(
    post,
    operation_id = "create_download",
    path = "/api/downloads",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    request_body = DownloadRequest,
    responses(
        (status = CREATED, description = "The download is ready to be fetched", body = Download),
        (status = ACCEPTED, description = "The server still makes the parts that some trimmed videos show; ask again after `Retry-After` seconds"),
        (status = BAD_REQUEST, description = "`invalid_request`, or `download_too_large` when the originals hold more than 32 GiB", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found` lists in `assetIds` the assets the user does not see", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_downloads`: the user has 16 downloads waiting to be fetched", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<DownloadRequest>,
) -> Result<Response, Error> {
    /// The parts of videos are copied about as fast as the disk reads.
    const ASK_AGAIN_AFTER: HeaderValue = HeaderValue::from_static("2");
    let mut assets = body.asset_ids;
    let mut seen = HashSet::new();
    assets.retain(|id| seen.insert(*id));
    if assets.is_empty() || assets.len() > MAX_ASSETS {
        return Err(Error::invalid_request("assetIds holds 1 to 1000 assets"));
    }
    let user = auth.user;
    let (storage, derived) = (state.storage().clone(), state.derived().clone());
    let (assets, to_make, needs_originals) = state
        .store()
        .read(move |conn| {
            let Listing { files, hidden, to_make } = downloads::files(conn, &storage, &derived, user, &assets)?;
            if !hidden.is_empty() {
                return Err(Error::Assets {
                    status: StatusCode::NOT_FOUND,
                    code: "asset_not_found",
                    message: "some assets are not visible",
                    asset_ids: hidden,
                });
            }
            downloads::check_size(&files)?;
            Ok((assets, to_make, downloads::needs_originals(&storage, &files)))
        })
        .await?;
    if needs_originals {
        state.storage().reach().visit().await?;
    }
    let mut waits = false;
    for job in to_make {
        waits |= is_coming(&state, job, Priority::Upload).await?;
    }
    if waits {
        return Ok((StatusCode::ACCEPTED, [(header::RETRY_AFTER, ASK_AGAIN_AFTER)]).into_response());
    }
    let id = state.downloads().create(user, assets).ok_or_else(|| {
        Error::client(StatusCode::TOO_MANY_REQUESTS, "too_many_downloads", "too many downloads are waiting")
    })?;
    Ok((StatusCode::CREATED, axum::Json(Download { id })).into_response())
}

#[utoipa::path(
    get,
    operation_id = "fetch_download",
    path = "/api/downloads/{id}",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The download")),
    responses(
        (status = OK, description = "A ZIP archive of the originals the assets show, stored as they are, under the names they arrived with; names that would clash get a number. An edited photo is a JPEG in full size instead, and its name ends in `-edited`; of a trimmed video it is the part it shows, as `/api/assets/{id}/trimmed` gives it, and its name ends in `-trimmed`. Assets the user no longer sees are left out. The response ends early with an error when the session or device is signed out or the server stops", content_type = "application/zip"),
        (status = BAD_REQUEST, description = "`invalid_request`, or `download_too_large` when the originals grew past 32 GiB", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`download_not_found`: unknown, of another user, run out, or none of its assets is still visible", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_downloads`: the user is fetching 4 downloads already", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn fetch(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> Result<Response, Error> {
    let not_found = || Error::not_found("download_not_found");
    let user = auth.user;
    let assets = state.downloads().assets(user, id).ok_or_else(not_found)?;
    let (storage, derived) = (state.storage().clone(), state.derived().clone());
    let files = state
        .store()
        .read(move |conn| {
            let Listing { files, .. } = downloads::files(conn, &storage, &derived, user, &assets)?;
            downloads::check_size(&files)?;
            Ok::<_, Error>(files)
        })
        .await?;
    if files.is_empty() {
        return Err(not_found());
    }
    zip_response(&state, &auth, Contents { files, ..Contents::default() }).await
}

/// Streams the archive to the user, who saves it.
pub(super) async fn zip_response(state: &AppState, auth: &Auth, contents: Contents) -> Result<Response, Error> {
    let length = contents.length();
    let body = downloads::archive(state, auth.user, auth.credential, contents).await?;
    let name = format!("{DISPLAY_NAME}-{}.zip", Timestamp::now().strftime("%Y-%m-%d"));
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(Error::internal)?;
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::{Cursor, Read};

    use axum::http::{Method, StatusCode, header};
    use elea_protocol::PhotoEdit;
    use http_body_util::BodyExt;
    use serde_json::json;
    use uuid::Uuid;
    use zip::ZipArchive;

    use crate::api::commands::edit_tests::applied;
    use crate::api::commands::trim_tests;
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, TestResponse, request};

    /// A visible photo in `session`'s personal library whose original holds `bytes`.
    async fn photo(app: &TestApp, session: &Session, bytes: &[u8], name: Option<&str>) -> Uuid {
        let asset = Uuid::now_v7();
        app.sql(
            "INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, captured_local, captured_nanos, \
               capture_source, created_at, seq) \
             SELECT ?1, l.id, ?2, 'image', 1, 1682944496, 0, 'local', 0, 1 FROM libraries l WHERE l.owner_id = ?2",
            [asset.to_string(), session.id.clone()],
        )
        .await;
        let resource = resource(app, asset, "photo", bytes, name).await;
        app.sql("UPDATE assets SET primary_resource_id = ?1 WHERE id = ?2", [resource.to_string(), asset.to_string()])
            .await;
        asset
    }

    async fn resource(app: &TestApp, asset: Uuid, role: &'static str, bytes: &[u8], name: Option<&str>) -> Uuid {
        let sha = Sha256::of(bytes);
        let path = app.state().storage().original_path(sha);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, bytes).expect("original");
        app.sql(
            "INSERT INTO blobs (sha256, size, created_at) VALUES (?1, ?2, 0) ON CONFLICT DO NOTHING",
            (sha.to_string(), i64::try_from(bytes.len()).expect("small")),
        )
        .await;
        let id = Uuid::now_v7();
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, original_filename, metadata, metadata_version, \
               kind, mime_type, camera_raw, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, '{}', 1, 'image', 'image/jpeg', 0, 0)",
            (id.to_string(), asset.to_string(), sha.to_string(), role, name.map(str::to_owned)),
        )
        .await;
        id
    }

    async fn create(app: &TestApp, session: &Session, assets: &[Uuid]) -> TestResponse {
        app.send(request(Method::POST, "/api/downloads").session(session).json(&json!({ "assetIds": assets }))).await
    }

    async fn download(app: &TestApp, session: &Session, assets: &[Uuid]) -> String {
        let created = create(app, session, assets).await;
        assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
        created.json()["id"].as_str().expect("an id").to_owned()
    }

    async fn fetch(app: &TestApp, session: &Session, id: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/downloads/{id}")).session(session).empty()).await
    }

    pub fn unzip(body: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut zip = ZipArchive::new(Cursor::new(body.to_vec())).expect("a ZIP archive");
        (0..zip.len())
            .map(|index| {
                let mut file = zip.by_index(index).expect("an entry");
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes).expect("its bytes");
                (file.name().expect("a name").into_owned(), bytes)
            })
            .collect()
    }

    #[tokio::test]
    async fn an_edited_photo_comes_as_edited_and_its_name_says_so() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = photo(&app, &anna, b"heic original", Some("IMG_0001.HEIC")).await;
        let other = photo(&app, &anna, b"already named so", Some("IMG_0001-edited.jpg")).await;
        let fetched = async || {
            let id = download(&app, &anna, &[other, asset]).await;
            unzip(&fetch(&app, &anna, &id).await.body).swap_remove(1)
        };
        app.sql(
            "INSERT INTO edits (asset_id, settings, state) VALUES (?1, ?2, 'pending')",
            (asset.to_string(), serde_json::to_string(&PhotoEdit::none().turned_by(1)).expect("settings")),
        )
        .await;
        let original = ("IMG_0001.HEIC".to_owned(), b"heic original".to_vec());
        assert_eq!(fetched().await, original, "until the edit is drawn");

        let rendering = Uuid::now_v7();
        app.sql(
            "UPDATE edits SET state = 'ready', rendering_id = ?1, rendered_settings = settings, rendered_at = 0, \
               source_sha256 = ?2, source_width = 4, source_height = 3, sha256 = ?2, size = 6, width = 3, height = 4, \
               thumbhash = x'00'",
            (rendering.to_string(), "a".repeat(64)),
        )
        .await;
        assert_eq!(fetched().await, original, "a picture that is not there does not break the download");
        let path = app.state().derived().edited_path(asset, rendering, None);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, b"edited").expect("picture");

        assert_eq!(fetched().await, ("IMG_0001-edited (2).jpg".to_owned(), b"edited".to_vec()));
    }

    #[tokio::test]
    async fn a_trimmed_video_comes_as_its_part_once_that_is_made() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let video = trim_tests::video(&app, &anna, 0).await;
        app.sql("UPDATE resources SET original_filename = 'MVI_1.MOV'", []).await;
        let other = photo(&app, &anna, b"a photo", Some("IMG_1.JPG")).await;
        applied(&app, &anna, &trim_tests::trim(video, trim_tests::GREEN)).await;
        let waits = async |jobs: i64| {
            let response = create(&app, &anna, &[video, other]).await;
            assert_eq!((response.status, response.body.len()), (StatusCode::ACCEPTED, 0));
            assert_eq!(response.headers[header::RETRY_AFTER], "2");
            let queued = "SELECT count(*) FROM jobs WHERE kind = 'copy_part' AND state = 'queued'";
            assert_eq!(app.query_i64(queued, []).await, jobs);
        };
        waits(0).await;
        trim_tests::cut(&app, video).await;
        waits(1).await;
        waits(1).await;
        trim_tests::copy(&app, video).await;

        let id = download(&app, &anna, &[video, other]).await;
        let files = unzip(&fetch(&app, &anna, &id).await.body);

        let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["MVI_1-trimmed.mp4", "IMG_1.JPG"]);
        assert_eq!(trim_tests::colours(&files[0].1), ["green"]);

        std::fs::remove_dir_all(app.state().derived().trimmed_dir()).expect("lost");
        app.sql("UPDATE jobs SET state = 'failed'", []).await;
        let id = download(&app, &anna, &[video]).await;
        let files = unzip(&fetch(&app, &anna, &id).await.body);
        assert_eq!(files[0].0, "MVI_1.MOV", "what cannot be made does not hold up the rest for good");
    }

    #[tokio::test]
    async fn streams_the_originals_the_assets_show_under_names_that_do_not_clash() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let edited = photo(&app, &anna, b"heic original", Some("IMG_0001.HEIC")).await;
        resource(&app, edited, "full_size_photo", b"edited jpeg", Some("FullSizeRender.jpg")).await;
        let same_name = photo(&app, &anna, b"another camera", Some("img_0001.jpg")).await;
        let nameless = photo(&app, &anna, b"no name", None).await;
        let unsafe_name = photo(&app, &anna, b"sneaky", Some("../../etc/passwd")).await;

        let id = download(&app, &anna, &[edited, same_name, nameless, edited, unsafe_name]).await;
        let response = fetch(&app, &anna, &id).await;

        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.headers[header::CONTENT_TYPE], "application/zip");
        assert_eq!(response.headers[header::CONTENT_LENGTH], response.body.len().to_string());
        let disposition = response.headers[header::CONTENT_DISPOSITION].to_str().expect("ASCII");
        assert!(disposition.starts_with("attachment; filename=\"Elea-") && disposition.ends_with(".zip\""));
        let files = unzip(&response.body);
        let expected: [(String, &[u8]); 4] = [
            ("IMG_0001.jpg".to_owned(), b"edited jpeg"),
            ("img_0001 (2).jpg".to_owned(), b"another camera"),
            (format!("{nameless}.jpg"), b"no name"),
            ("passwd.jpg".to_owned(), b"sneaky"),
        ];
        assert_eq!(files, expected.map(|(name, bytes)| (name, bytes.to_vec())));
        assert_eq!(fetch(&app, &anna, &id).await.body, response.body, "a download can be fetched again");
    }

    #[tokio::test]
    async fn only_assets_the_user_sees_can_be_downloaded() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let own = photo(&app, &anna, b"anna's", Some("a.jpg")).await;
        let other = photo(&app, &ben, b"ben's", Some("b.jpg")).await;
        let unknown = Uuid::now_v7();

        let refused = create(&app, &anna, &[own, other, unknown]).await;

        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        assert_eq!(refused.json()["assetIds"], json!([other, unknown]));
    }

    #[tokio::test]
    async fn a_download_is_fetched_only_by_its_user() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = download(&app, &anna, &[photo(&app, &anna, b"anna's", Some("a.jpg")).await]).await;

        for id in [id.as_str(), &Uuid::now_v7().to_string()] {
            let refused = fetch(&app, &ben, id).await;
            assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "download_not_found".to_owned()));
        }
        let anonymous = app.send(request(Method::GET, &format!("/api/downloads/{id}")).empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn assets_that_are_no_longer_visible_are_left_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let kept = photo(&app, &anna, b"kept", Some("kept.jpg")).await;
        let gone = photo(&app, &anna, b"gone", Some("gone.jpg")).await;
        let id = download(&app, &anna, &[kept, gone]).await;
        let only_gone = download(&app, &anna, &[gone]).await;
        app.sql(
            "UPDATE assets SET library_id = (SELECT id FROM libraries WHERE owner_id = ?1) WHERE id = ?2",
            [ben.id.clone(), gone.to_string()],
        )
        .await;

        let response = fetch(&app, &anna, &id).await;

        assert_eq!(unzip(&response.body), [("kept.jpg".to_owned(), b"kept".to_vec())]);
        let refused = fetch(&app, &anna, &only_gone).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "download_not_found".to_owned()));
    }

    #[tokio::test]
    async fn a_download_holds_one_to_a_thousand_assets() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let own = photo(&app, &anna, b"anna's", Some("a.jpg")).await;

        let many: Vec<Uuid> = (0..1001).map(|_| Uuid::now_v7()).collect();
        for assets in [&[][..], &many] {
            let refused = create(&app, &anna, assets).await;
            assert_eq!((refused.status, refused.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        let stray = app
            .send(
                request(Method::POST, "/api/downloads")
                    .session(&anna)
                    .json(&json!({ "assetIds": [own], "names": "mine" })),
            )
            .await;
        assert_eq!(stray.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn a_download_of_more_than_32_gib_is_refused() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let big = photo(&app, &anna, b"pretends to be big", Some("big.mov")).await;
        let small = photo(&app, &anna, b"small", Some("small.jpg")).await;
        let id = download(&app, &anna, &[big, small]).await;
        app.sql(
            "UPDATE blobs SET size = ?1 WHERE sha256 = ?2",
            (32_i64 << 30, Sha256::of(b"pretends to be big").to_string()),
        )
        .await;

        let refused = create(&app, &anna, &[big, small]).await;
        let grown = fetch(&app, &anna, &id).await;

        for response in [refused, grown] {
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "download_too_large".to_owned()));
        }
    }

    #[tokio::test]
    async fn a_download_breaks_off_when_its_original_does_not_match() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let missing = photo(&app, &anna, b"missing", Some("missing.jpg")).await;
        let shrunk = photo(&app, &anna, b"shrunk", Some("shrunk.jpg")).await;
        std::fs::remove_file(app.state().storage().original_path(Sha256::of(b"missing"))).expect("removed");
        std::fs::write(app.state().storage().original_path(Sha256::of(b"shrunk")), b"shr").expect("shrunk");

        for asset in [missing, shrunk] {
            let id = download(&app, &anna, &[asset]).await;
            let response = app.open(request(Method::GET, &format!("/api/downloads/{id}")).session(&anna).empty()).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert!(response.into_body().collect().await.is_err(), "the body ends with an error");
        }
    }

    #[tokio::test]
    async fn a_download_breaks_off_when_its_session_signs_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let large = vec![7; 8 << 20];
        let id = download(&app, &anna, &[photo(&app, &anna, &large, Some("large.jpg")).await]).await;
        let response = app.open(request(Method::GET, &format!("/api/downloads/{id}")).session(&anna).empty()).await;

        let signed_out = app.send(request(Method::DELETE, "/api/auth/session").session(&anna).empty()).await;

        assert_eq!(signed_out.status, StatusCode::NO_CONTENT);
        assert!(response.into_body().collect().await.is_err(), "the body ends with an error");
    }

    #[tokio::test]
    async fn the_number_of_downloads_waiting_is_limited() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let own = photo(&app, &anna, b"anna's", Some("a.jpg")).await;
        for _ in 0..16 {
            download(&app, &anna, &[own]).await;
        }

        let refused = create(&app, &anna, &[own]).await;

        assert_eq!((refused.status, refused.error()), (StatusCode::TOO_MANY_REQUESTS, "too_many_downloads".to_owned()));
    }
}
