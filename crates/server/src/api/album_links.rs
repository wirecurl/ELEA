//! Links an album's owner makes to show it to people without an account.

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{AlbumLink, AlbumLinkCreate, AlbumLinkCreated, AlbumLinkUpdate, Change, ErrorBody, LinkAccess};
use rusqlite::Connection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::Auth;
use crate::auth::token::Token;
use crate::db::album_links::{NewLink, Update};
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::state::AppState;
use crate::{db, validate};

#[utoipa::path(
    get,
    operation_id = "list_album_links",
    path = "/api/albums/{id}/links",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "One of the user's albums")),
    responses(
        (status = OK, description = "The album's links, newest first", body = [AlbumLink]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Path(album): Path<Uuid>,
) -> Result<axum::Json<Vec<AlbumLink>>, Error> {
    let links = state
        .store()
        .read(move |conn| {
            db::album_access::check_owner(conn, auth.user, album)?;
            Ok::<_, Error>(db::album_links::list(conn, album)?)
        })
        .await?;
    Ok(axum::Json(links))
}

#[utoipa::path(
    post,
    operation_id = "create_album_link",
    path = "/api/albums/{id}/links",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "One of the user's albums")),
    request_body = AlbumLinkCreate,
    responses(
        (status = CREATED, description = "The link with its token, shown only here", body = AlbumLinkCreated),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_link_label`, `invalid_link_expiry` or `invalid_password`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`future_photos_not_accepted` for a smart album without `acceptsFuturePhotos`, `album_not_shareable` when its criteria leave something out; `smart_album` or, unless an admin turned that on, `guest_uploads_disabled` for a link through which guests add", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Path(album): Path<Uuid>,
    Json(body): Json<AlbumLinkCreate>,
) -> Result<(StatusCode, axum::Json<AlbumLinkCreated>), Error> {
    let now = db::now();
    let label = body.label.as_deref().map(label).transpose()?;
    let expires_at = body.expires_at.map(|time| expiry(time, None, now)).transpose()?;
    let password_hash = match body.password {
        Some(password) => Some(hash(&state, password).await?),
        None => None,
    };
    let token = Token::generate().map_err(Error::internal)?;
    let hash = token.hash();
    let link = state
        .change(move |tx| {
            db::album_access::check_owner(tx, auth.user, album)?;
            db::album_rules::check_handing_out(tx, album, body.accepts_future_photos)?;
            check_access(tx, album, body.access)?;
            let new = NewLink {
                album,
                token: hash,
                label: label.as_deref(),
                password_hash: password_hash.as_deref(),
                expires_at,
                allow_downloads: body.allow_downloads,
                originals: body.originals,
                access: body.access,
            };
            Ok(db::album_links::create(tx, auth.user, &new, now)?)
        })
        .await?;
    let url = state.config().public_url.as_ref().map(|public_url| public_url.album_link_url(&token));
    Ok((StatusCode::CREATED, axum::Json(AlbumLinkCreated { link, token: token.as_str().to_owned(), url })))
}

#[utoipa::path(
    patch,
    operation_id = "update_album_link",
    path = "/api/albums/{id}/links/{linkId}",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "One of the user's albums"),
        ("linkId" = Uuid, Path, description = "One of its links"),
    ),
    request_body = AlbumLinkUpdate,
    responses(
        (status = OK, description = "The link as it is now", body = AlbumLink),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_link_label`, `invalid_link_expiry` or `invalid_password`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found` or `link_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`smart_album` or `guest_uploads_disabled` when guests should add from now on, as for `POST /api/albums/{id}/links`", body = ErrorBody),
    )
)]
pub(super) async fn update(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, id)): Path<(Uuid, Uuid)>,
    Json(body): Json<AlbumLinkUpdate>,
) -> Result<axum::Json<AlbumLink>, Error> {
    let now = db::now();
    let label = match body.label {
        Change::Keep => Change::Keep,
        Change::Remove => Change::Remove,
        Change::Set(text) => Change::Set(label(&text)?),
    };
    let password_hash = match body.password {
        Change::Keep => Change::Keep,
        Change::Remove => Change::Remove,
        Change::Set(password) => Change::Set(hash(&state, password).await?),
    };
    let link = state
        .change(move |tx| {
            db::album_access::check_owner(tx, auth.user, album)?;
            let current = db::album_links::get(tx, album, id)?.ok_or_else(link_not_found)?;
            let expires_at = match body.expires_at {
                Change::Keep => Change::Keep,
                Change::Remove => Change::Remove,
                Change::Set(time) => Change::Set(expiry(time, current.expires_at, now)?),
            };
            if let Some(access) = body.access.filter(|access| *access != current.access) {
                check_access(tx, album, access)?;
            }
            let update = Update {
                label: as_str(&label),
                expires_at,
                password_hash: as_str(&password_hash),
                allow_downloads: body.allow_downloads,
                originals: body.originals,
                access: body.access,
            };
            db::album_links::update(tx, auth.user, album, id, &update)?.ok_or_else(link_not_found)
        })
        .await?;
    Ok(axum::Json(link))
}

#[utoipa::path(
    delete,
    operation_id = "revoke_album_link",
    path = "/api/albums/{id}/links/{linkId}",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "One of the user's albums"),
        ("linkId" = Uuid, Path, description = "The link to revoke"),
    ),
    responses(
        (status = NO_CONTENT, description = "The link no longer works"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found` or `link_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn revoke(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, Error> {
    state
        .change(move |tx| {
            db::album_access::check_owner(tx, auth.user, album)?;
            if db::album_links::delete(tx, auth.user, album, id)? { Ok(()) } else { Err(link_not_found()) }
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn link_not_found() -> Error {
    Error::not_found("link_not_found")
}

/// Guests may add only to albums filled by hand, and only while an admin lets them.
fn check_access(conn: &Connection, album: Uuid, access: LinkAccess) -> Result<(), Error> {
    if !access.adds() {
        return Ok(());
    }
    db::album_rules::check_by_hand(conn, album)?;
    if db::settings::guests_may_add(conn)? {
        Ok(())
    } else {
        Err(Error::conflict("guest_uploads_disabled", "an admin has not turned on that guests may add photos"))
    }
}

fn label(text: &str) -> Result<String, Error> {
    validate::display_name(text, "invalid_link_label")
}

/// An expiry must lie ahead, unless it is the one the link has already.
fn expiry(time: OffsetDateTime, current: Option<OffsetDateTime>, now: i64) -> Result<i64, Error> {
    let seconds = time.unix_timestamp();
    if seconds > now || current.is_some_and(|current| current.unix_timestamp() == seconds) {
        Ok(seconds)
    } else {
        Err(Error::bad_request("invalid_link_expiry", "a link's expiry lies in the future"))
    }
}

async fn hash(state: &AppState, password: String) -> Result<String, Error> {
    validate::password(&password)?;
    state.passwords().hash(password).await
}

fn as_str(change: &Change<String>) -> Change<&str> {
    match change {
        Change::Keep => Change::Keep,
        Change::Remove => Change::Remove,
        Change::Set(text) => Change::Set(text),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::asset;
    use crate::api::commands::tests::command;
    use crate::testing::{Session, TestApp, TestResponse, request};

    /// A new album of `session` holding `assets`.
    pub(crate) async fn album(app: &TestApp, session: &Session, assets: &[Uuid]) -> Uuid {
        let album = Uuid::now_v7();
        let created =
            command(app, session, &json!({ "type": "createAlbum", "albumId": album, "name": "Summer" })).await;
        assert_eq!(created.status, StatusCode::OK);
        if !assets.is_empty() {
            let added =
                command(app, session, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;
            assert_eq!(added.status, StatusCode::OK);
        }
        album
    }

    pub(crate) async fn create(app: &TestApp, session: &Session, album: Uuid, body: &Value) -> TestResponse {
        app.send(request(Method::POST, &format!("/api/albums/{album}/links")).session(session).json(body)).await
    }

    /// A new link to `album`: its id and token.
    pub(crate) async fn link(app: &TestApp, session: &Session, album: Uuid, body: &Value) -> (Uuid, String) {
        let response = create(app, session, album, body).await;
        assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
        let created = response.json();
        let id = created["link"]["id"].as_str().expect("an id").parse().expect("a UUID");
        (id, created["token"].as_str().expect("a token").to_owned())
    }

    pub(crate) async fn update(
        app: &TestApp,
        session: &Session,
        album: Uuid,
        link: Uuid,
        body: &Value,
    ) -> TestResponse {
        app.send(request(Method::PATCH, &format!("/api/albums/{album}/links/{link}")).session(session).json(body)).await
    }

    async fn list(app: &TestApp, session: &Session, album: Uuid) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/albums/{album}/links")).session(session).empty()).await
    }

    async fn revoke(app: &TestApp, session: &Session, album: Uuid, link: Uuid) -> TestResponse {
        app.send(request(Method::DELETE, &format!("/api/albums/{album}/links/{link}")).session(session).empty()).await
    }

    fn error(response: &TestResponse) -> (StatusCode, String) {
        (response.status, response.error())
    }

    #[tokio::test]
    async fn an_owner_creates_lists_changes_and_revokes_links() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let album = album(&app, &anna, &[]).await;

        let response = create(
            &app,
            &anna,
            album,
            &json!({ "label": "  Grandma ", "expiresAt": "2099-01-31T22:59:59Z", "password": "a long secret", "allowDownloads": true }),
        )
        .await;

        assert_eq!(response.status, StatusCode::CREATED);
        let created = response.json();
        let token = created["token"].as_str().expect("a token");
        assert_eq!(token.len(), 43, "256 bits in base64url");
        assert_eq!(created["url"], Value::Null, "the server has no public URL");
        let link = &created["link"];
        assert_eq!(
            (&link["label"], &link["expiresAt"], &link["hasPassword"], &link["allowDownloads"]),
            (&json!("Grandma"), &json!("2099-01-31T22:59:59Z"), &json!(true), &json!(true))
        );
        assert_eq!(list(&app, &anna, album).await.json(), json!([link]));
        let stored = app.query_text("SELECT hex(token_hash) || password_hash FROM album_links").await;
        assert!(!stored.contains(token) && !stored.contains("a long secret"), "only hashes are stored");
        assert_eq!(link["originals"], false, "downloads tell nothing unless somebody wants them to");
        let second = create(&app, &anna, album, &json!({ "originals": true })).await.json();
        assert_eq!(second["link"]["originals"], true);
        assert_eq!(
            (&second["link"]["label"], &second["link"]["hasPassword"], &second["link"]["allowDownloads"]),
            (&Value::Null, &json!(false), &json!(false))
        );
        assert_ne!(second["token"], created["token"]);
        assert_eq!(list(&app, &anna, album).await.json()[0]["id"], second["link"]["id"], "newest first");

        let id: Uuid = link["id"].as_str().expect("an id").parse().expect("a UUID");
        let changed = update(
            &app,
            &anna,
            album,
            id,
            &json!({ "label": null, "expiresAt": null, "password": null, "allowDownloads": false }),
        )
        .await;
        assert_eq!(changed.status, StatusCode::OK);
        let changed = changed.json();
        assert_eq!(
            (&changed["label"], &changed["expiresAt"], &changed["hasPassword"], &changed["allowDownloads"]),
            (&Value::Null, &Value::Null, &json!(false), &json!(false))
        );
        for originals in [true, false] {
            let changed = update(&app, &anna, album, id, &json!({ "originals": originals })).await.json();
            assert_eq!(changed["originals"], originals);
        }
        update(&app, &anna, album, id, &json!({ "originals": true })).await;
        let relabelled = update(&app, &anna, album, id, &json!({ "label": "Ben", "password": "another secret" })).await;
        assert_eq!(relabelled.json()["originals"], true, "what an update does not name stays");
        assert_eq!((&relabelled.json()["label"], &relabelled.json()["hasPassword"]), (&json!("Ben"), &json!(true)));

        assert_eq!(revoke(&app, &anna, album, id).await.status, StatusCode::NO_CONTENT);
        assert_eq!(list(&app, &anna, album).await.json().as_array().map(Vec::len), Some(1));
        let not_found = (StatusCode::NOT_FOUND, "link_not_found".to_owned());
        assert_eq!(error(&revoke(&app, &anna, album, id).await), not_found);
        assert_eq!(error(&update(&app, &anna, album, id, &json!({ "label": "Again" })).await), not_found);
    }

    #[tokio::test]
    async fn the_link_is_whole_when_the_server_knows_its_public_url() {
        let app = TestApp::with(|config| {
            config.public_url = crate::config::PublicUrl::parse("https://photos.example.org").ok();
        });
        let anna = app.sign_up("anna", false).await;
        let album = album(&app, &anna, &[]).await;

        let created = create(&app, &anna, album, &json!({})).await.json();

        let token = created["token"].as_str().expect("a token");
        assert_eq!(created["url"], json!(format!("https://photos.example.org/s/{token}")));
    }

    #[tokio::test]
    async fn only_the_owner_reaches_the_links_of_an_album() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let annas = album(&app, &anna, &[]).await;
        let other = album(&app, &anna, &[]).await;
        let (id, _) = link(&app, &anna, annas, &json!({})).await;
        let album_not_found = (StatusCode::NOT_FOUND, "album_not_found".to_owned());

        assert_eq!(error(&list(&app, &ben, annas).await), album_not_found);
        assert_eq!(error(&create(&app, &ben, annas, &json!({})).await), album_not_found);
        assert_eq!(error(&update(&app, &ben, annas, id, &json!({ "label": "Mine" })).await), album_not_found);
        assert_eq!(error(&revoke(&app, &ben, annas, id).await), album_not_found);
        assert_eq!(error(&list(&app, &ben, Uuid::now_v7()).await), album_not_found);
        let link_not_found = (StatusCode::NOT_FOUND, "link_not_found".to_owned());
        assert_eq!(error(&revoke(&app, &anna, other, id).await), link_not_found, "a link of another album");
        assert_eq!(error(&update(&app, &anna, other, id, &json!({})).await), link_not_found);
        assert_eq!(app.query_i64("SELECT count(*) FROM album_links", []).await, 1);
        let unauthenticated = app.send(request(Method::GET, &format!("/api/albums/{annas}/links")).empty()).await;
        assert_eq!(error(&unauthenticated), (StatusCode::UNAUTHORIZED, "unauthenticated".to_owned()));
    }

    #[tokio::test]
    async fn rejects_invalid_link_fields() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let album = album(&app, &anna, &[]).await;
        let (id, _) = link(&app, &anna, album, &json!({ "expiresAt": "2099-01-01T00:00:00Z" })).await;

        for (body, code) in [
            (json!({ "label": "" }), "invalid_link_label"),
            (json!({ "label": "   " }), "invalid_link_label"),
            (json!({ "label": "a".repeat(101) }), "invalid_link_label"),
            (json!({ "label": "line\nbreak" }), "invalid_link_label"),
            (json!({ "expiresAt": "2001-01-01T00:00:00Z" }), "invalid_link_expiry"),
            (json!({ "password": "short" }), "invalid_password"),
            (json!({ "password": "a".repeat(1025) }), "invalid_password"),
            (json!({ "token": "mine" }), "invalid_request"),
            (json!({ "expiresAt": "tomorrow" }), "invalid_request"),
        ] {
            assert_eq!(
                error(&create(&app, &anna, album, &body).await),
                (StatusCode::BAD_REQUEST, code.to_owned()),
                "{body}"
            );
            assert_eq!(
                error(&update(&app, &anna, album, id, &body).await),
                (StatusCode::BAD_REQUEST, code.to_owned()),
                "{body}"
            );
        }
        assert_eq!(app.query_i64("SELECT count(*) FROM album_links", []).await, 1);

        app.sql("UPDATE album_links SET expires_at = 978307200", []).await;
        let kept =
            update(&app, &anna, album, id, &json!({ "expiresAt": "2001-01-01T00:00:00Z", "label": "Old" })).await;
        assert_eq!(kept.status, StatusCode::OK, "an expiry it has already stands");
        assert_eq!(kept.json()["expiresAt"], "2001-01-01T00:00:00Z");
    }

    #[tokio::test]
    async fn a_change_to_a_link_reaches_only_its_owners_clients() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let album = album(&app, &anna, &[]).await;
        let bens_latest = app.latest(&ben).await;
        let seq = || app.query_i64("SELECT value FROM sequence", []);

        let (id, _) = link(&app, &anna, album, &json!({ "label": "Grandma" })).await;
        let created = seq().await;
        assert_eq!(app.latest(&anna).await, created);
        assert_eq!(
            update(&app, &anna, album, id, &json!({ "label": "Grandma", "allowDownloads": false })).await.status,
            StatusCode::OK
        );
        assert_eq!(seq().await, created, "a change that changes nothing");
        assert_eq!(update(&app, &anna, album, id, &json!({ "allowDownloads": true })).await.status, StatusCode::OK);
        assert_eq!(app.latest(&anna).await, seq().await);
        assert!(seq().await > created);
        assert_eq!(revoke(&app, &anna, album, id).await.status, StatusCode::NO_CONTENT);
        assert_eq!(app.latest(&anna).await, seq().await);

        assert_eq!(app.latest(&ben).await, bens_latest);
    }

    #[tokio::test]
    async fn deleting_the_album_deletes_its_links() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let shown = asset(&app, &anna).await;
        let album = album(&app, &anna, &[shown]).await;
        let (_, token) = link(&app, &anna, album, &json!({ "password": "a long secret" })).await;
        let unlocked = app
            .send(
                request(Method::POST, &format!("/api/public/links/{token}/unlock"))
                    .json(&json!({ "password": "a long secret" })),
            )
            .await;
        assert_eq!(unlocked.status, StatusCode::NO_CONTENT);

        let deleted = command(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": album })).await;

        assert_eq!(deleted.status, StatusCode::OK);
        assert_eq!(app.query_i64("SELECT count(*) FROM album_links", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM album_link_grants", []).await, 0);
        let response = app.send(request(Method::GET, &format!("/api/public/links/{token}")).empty()).await;
        assert_eq!(error(&response), (StatusCode::NOT_FOUND, "link_not_found".to_owned()));
    }
}
