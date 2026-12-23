//! Album links as their visitors use them, without an account. Every route takes the link's token, and a link with a
//! password also wants the cookie that entering it set. Unknown, expired and revoked links answer alike, and every
//! asset is checked against the album, so no other asset can be reached through a link.
//!
//! Of an edited photo a visitor gets the edited picture and nothing else: what was cut away may have been cut away on
//! purpose.

use std::net::IpAddr;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, LinkUnlock, Paging, PublicAlbum, PublicAssetPage};
use rusqlite::Connection;
use tower_http::set_header::SetResponseHeaderLayer;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::Window;
use super::album_links::link_not_found;
use super::assets::{Picture, edited, media_type, render, rendition, serve};
use super::video::play;
use crate::auth::throttle::Key;
use crate::auth::token::{Token, TokenHash};
use crate::config::PublicUrl;
use crate::db::album_links::{GRANT_LIFETIME, Live};
use crate::derived::Rendition;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{auth, db, validate};

/// The cookie that shows a visitor entered a link's password, scoped to that link's routes.
pub(super) const LINK_COOKIE: &str = "elea_link";

/// The link routes, with headers that keep their pages out of search engines and their tokens out of `Referer`.
pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(album))
        .routes(routes!(unlock))
        .routes(routes!(assets))
        .routes(routes!(thumbnail))
        .routes(routes!(preview))
        .routes(routes!(video))
        .routes(routes!(original))
        .layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .layer(noindex())
        .layer(no_referrer())
}

pub(super) fn noindex() -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(HeaderName::from_static("x-robots-tag"), HeaderValue::from_static("noindex"))
}

pub(super) fn no_referrer() -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"))
}

#[utoipa::path(
    get,
    operation_id = "show_link_album",
    path = "/api/public/links/{token}",
    tag = "links",
    security((), ("link" = [])),
    params(("token" = String, Path, description = "The link's token")),
    responses(
        (status = OK, description = "The album the link shows", body = PublicAlbum),
        (status = UNAUTHORIZED, description = "`link_password_required`: enter the password with `POST /api/public/links/{token}/unlock` first", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`: unknown, expired or revoked", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn album(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path(token): Path<String>,
) -> Result<axum::Json<PublicAlbum>, Error> {
    let link = open(&state, &token, &headers, client).await?;
    let album = state.store().read(move |conn| Ok::<_, Error>(db::album_links::album(conn, &link)?)).await?;
    Ok(axum::Json(album))
}

#[utoipa::path(
    post,
    operation_id = "unlock_link",
    path = "/api/public/links/{token}/unlock",
    tag = "links",
    params(("token" = String, Path, description = "The link's token")),
    request_body = LinkUnlock,
    responses(
        (status = NO_CONTENT, description = "The password is right, or the link has none. The cookie that opens the link for 12 hours is set"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`wrong_link_password`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`: unknown, expired or revoked", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn unlock(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path(token): Path<String>,
    Json(body): Json<LinkUnlock>,
) -> Result<Response, Error> {
    let public_url = state.config().public_url.as_ref();
    if auth::is_cross_site(&headers, public_url) {
        return Err(Error::origin_not_allowed());
    }
    let link = find(&state, &token, client).await?;
    let Some(password_hash) = link.password_hash else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let keys = [Key::address(client), Key::Link(link.id)];
    state.throttle().attempt(&keys, Instant::now()).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let matches = validate::password(&body.password).is_ok()
        && state.passwords().verify(body.password, Some(password_hash)).await?;
    if !matches {
        return Err(Error::client(StatusCode::UNAUTHORIZED, "wrong_link_password", "the link's password is wrong"));
    }
    state.throttle().succeeded(&keys);
    let grant = Token::generate().map_err(Error::internal)?;
    let (hash, id, now) = (grant.hash(), link.id, db::now());
    state.store().write(move |tx| Ok::<_, Error>(db::album_links::grant(tx, id, hash, now)?)).await?;
    let cookie = grant_cookie(&token, &grant, public_url)?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

#[utoipa::path(
    get,
    operation_id = "list_link_assets",
    path = "/api/public/links/{token}/assets",
    tag = "links",
    security((), ("link" = [])),
    params(("token" = String, Path, description = "The link's token"), Paging),
    responses(
        (status = OK, description = "What the album's owner sees in it now, outside the trash, by capture time, oldest first", body = PublicAssetPage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn assets(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path(token): Path<String>,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<PublicAssetPage>, Error> {
    let Window { offset, limit } = Window::of(paging)?;
    let link = open(&state, &token, &headers, client).await?;
    let (assets, has_more) =
        state.store().read(move |conn| Ok::<_, Error>(db::album_links::assets(conn, &link, offset, limit)?)).await?;
    Ok(axum::Json(PublicAssetPage { assets, has_more }))
}

#[utoipa::path(
    get,
    operation_id = "link_asset_thumbnail",
    path = "/api/public/links/{token}/assets/{id}/thumbnail",
    tag = "links",
    security((), ("link" = [])),
    params(("token" = String, Path, description = "The link's token"), ("id" = Uuid, Path, description = "An asset the link shows")),
    responses(
        (status = OK, description = "A JPEG that fits 512 x 512 pixels", content_type = "image/jpeg"),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found` or `asset_not_found`; `not_ready` while it is being made; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn thumbnail(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path((token, asset)): Path<(String, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let link = open(&state, &token, &headers, client).await?;
    let visible = move |conn: &Connection| db::album_links::shows(conn, &link, asset);
    rendition(&state, asset, Rendition::Thumbnail, Picture::EditedOnly, request, visible).await
}

#[utoipa::path(
    get,
    operation_id = "link_asset_preview",
    path = "/api/public/links/{token}/assets/{id}/preview",
    tag = "links",
    security((), ("link" = [])),
    params(("token" = String, Path, description = "The link's token"), ("id" = Uuid, Path, description = "An asset the link shows")),
    responses(
        (status = OK, description = "A JPEG that fits 2048 x 2048 pixels", content_type = "image/jpeg"),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found` or `asset_not_found`; `not_ready` while it is being made; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn preview(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path((token, asset)): Path<(String, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let link = open(&state, &token, &headers, client).await?;
    let visible = move |conn: &Connection| db::album_links::shows(conn, &link, asset);
    rendition(&state, asset, Rendition::Preview, Picture::EditedOnly, request, visible).await
}

#[utoipa::path(
    get,
    operation_id = "link_asset_video",
    path = "/api/public/links/{token}/assets/{id}/video",
    tag = "links",
    security((), ("link" = [])),
    params(
        ("token" = String, Path, description = "The link's token"),
        ("id" = Uuid, Path, description = "An asset the link shows"),
        ("codecs" = String, Query, description = "The codecs the client decodes, as for `GET /api/assets/{id}/video`"),
    ),
    responses(
        (status = OK, description = "The video, as for `GET /api/assets/{id}/video`", content_type = "video/mp4"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = ACCEPTED, description = "The transcode is being made; ask again after `Retry-After` seconds"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`, `asset_not_found`, `video_not_found` or `rendition_unavailable`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server for the transcode, which is made once there is", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn video(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path((token, asset)): Path<(String, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let link = open(&state, &token, &headers, client).await?;
    play(&state, asset, request, move |conn| {
        if !db::album_links::shows(conn, &link, asset)? {
            return Err(Error::not_found("asset_not_found"));
        }
        if db::edits::settings(conn, asset)?.is_some() {
            return Err(Error::not_found("video_not_found"));
        }
        Ok(())
    })
    .await
}

#[utoipa::path(
    get,
    operation_id = "link_asset_original",
    path = "/api/public/links/{token}/assets/{id}/original",
    tag = "links",
    security((), ("link" = [])),
    params(("token" = String, Path, description = "The link's token"), ("id" = Uuid, Path, description = "An asset the link shows")),
    responses(
        (status = OK, description = "The original of the file the asset shows, unchanged with all its metadata, or an edited photo in full size as a JPEG without them, as a download named after the asset", content_type = "application/octet-stream"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = FORBIDDEN, description = "`downloads_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found` or `asset_not_found`; `not_ready` or `rendition_unavailable` when an edit is not drawn", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn original(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path((token, asset)): Path<(String, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let link = open(&state, &token, &headers, client).await?;
    if !link.allow_downloads {
        return Err(Error::client(StatusCode::FORBIDDEN, "downloads_not_allowed", "this link allows no downloads"));
    }
    let derived = state.derived().clone();
    let (source, edited) = state
        .store()
        .read(move |conn| {
            let shown = if db::album_links::shows(conn, &link, asset)? {
                db::assets::display_source(conn, asset)?
            } else {
                None
            };
            let shown = shown.ok_or_else(|| Error::not_found("asset_not_found"))?;
            Ok::<_, Error>((shown, edited(conn, &derived, asset, None, Picture::EditedOnly)?))
        })
        .await?;
    let (mut response, mime_type, filename) = if let Some((path, job)) = edited {
        let served = match path {
            Some(path) => serve(&path, request).await,
            None => None,
        };
        let Some(served) = served else {
            return Err(render(&state, job).await?);
        };
        (served, Some(db::edits::MIME_TYPE.to_owned()), Some(db::edits::filename(None)))
    } else {
        let Some(served) = serve(&state.storage().original_path(source.sha256), request).await else {
            return Err(Error::internal(format!("the original {} is missing", source.sha256)));
        };
        (served, source.mime_type, source.filename)
    };
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type(mime_type.as_deref()));
    headers.insert(header::CONTENT_DISPOSITION, attachment(asset, filename.as_deref()));
    // The asset may come to show another file, a RAW or an edit, under the same address.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    Ok(response)
}

/// The link a token opens, with the password entered when it has one.
async fn open(state: &AppState, token: &str, headers: &HeaderMap, client: IpAddr) -> Result<Live, Error> {
    let link = find(state, token, client).await?;
    if link.password_hash.is_none() {
        return Ok(link);
    }
    let grants: Vec<TokenHash> = grant_cookies(headers).map(|grant| grant.hash()).collect();
    let (id, now) = (link.id, db::now());
    let granted = !grants.is_empty()
        && state.store().read(move |conn| Ok::<_, Error>(db::album_links::is_granted(conn, id, &grants, now)?)).await?;
    if granted {
        Ok(link)
    } else {
        Err(Error::client(StatusCode::UNAUTHORIZED, "link_password_required", "enter the link's password first"))
    }
}

/// The live link of a token. Tokens that open nothing count against the client's address, so nobody can try many.
async fn find(state: &AppState, token: &str, client: IpAddr) -> Result<Live, Error> {
    let keys = [Key::link_tokens(client)];
    state.throttle().check(&keys, Instant::now()).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let found = match Token::parse(token) {
        Some(token) => {
            let (hash, now) = (token.hash(), db::now());
            state.store().read(move |conn| Ok::<_, Error>(db::album_links::find_live(conn, hash, now)?)).await?
        }
        None => None,
    };
    found.ok_or_else(|| {
        state.throttle().failed(&keys, Instant::now());
        link_not_found()
    })
}

/// The well-formed grant tokens among the request's cookies; a browser sends one per link it entered a password for.
fn grant_cookies(headers: &HeaderMap) -> impl Iterator<Item = Token> + '_ {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, _)| *name == LINK_COOKIE)
        .filter_map(|(_, value)| Token::parse(value))
}

/// The cookie of a grant, sent only to the routes of the link it was granted for.
fn grant_cookie(link: &str, grant: &Token, public_url: Option<&PublicUrl>) -> Result<HeaderValue, Error> {
    let secure = if public_url.is_some_and(PublicUrl::is_secure) { "; Secure" } else { "" };
    let cookie = format!(
        "{LINK_COOKIE}={}; Path=/api/public/links/{link}; HttpOnly; SameSite=Strict; Max-Age={GRANT_LIFETIME}{secure}",
        grant.as_str()
    );
    // The link token was parsed as base64url, so the cookie is always a valid header.
    HeaderValue::try_from(cookie).map_err(Error::internal)
}

/// A download named after the asset, keeping only the extension of the original file name.
fn attachment(asset: Uuid, filename: Option<&str>) -> HeaderValue {
    let extension = filename
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension)
        .filter(|extension| (1..=8).contains(&extension.len()) && extension.bytes().all(|b| b.is_ascii_alphanumeric()));
    let name = match extension {
        Some(extension) => format!("{asset}.{}", extension.to_ascii_lowercase()),
        None => asset.to_string(),
    };
    match HeaderValue::try_from(format!("attachment; filename=\"{name}\"")) {
        Ok(value) => value,
        // A UUID and ASCII letters and digits make a valid header.
        Err(error) => unreachable!("invalid content disposition: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use axum::http::{Method, StatusCode, header};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::album_links::tests::{album, link, update};
    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::shared_with;
    use crate::derived::Rendition;
    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

    async fn get(app: &TestApp, uri: &str) -> TestResponse {
        app.send(request(Method::GET, uri).empty()).await
    }

    async fn get_with(app: &TestApp, uri: &str, cookie: &str) -> TestResponse {
        app.send(request(Method::GET, uri).header(header::COOKIE, cookie).empty()).await
    }

    async fn unlock(app: &TestApp, token: &str, password: &str, from: [u8; 4]) -> TestResponse {
        app.send(
            request(Method::POST, &format!("/api/public/links/{token}/unlock"))
                .from(from)
                .json(&json!({ "password": password })),
        )
        .await
    }

    fn error(response: &TestResponse) -> (StatusCode, String) {
        (response.status, response.error())
    }

    fn ids(page: &Value) -> Vec<Value> {
        page["assets"].as_array().expect("assets").iter().map(|asset| asset["id"].clone()).collect()
    }

    async fn shown(app: &TestApp, token: &str) -> Vec<Value> {
        let response = get(app, &format!("/api/public/links/{token}/assets")).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        ids(&response.json())
    }

    /// Writes a derived image of `asset`, as a finished job would.
    fn derived(app: &TestApp, asset: Uuid, rendition: Rendition) {
        let path = app.state().derived().path(asset, rendition);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, b"jpeg bytes").expect("rendition");
    }

    /// An asset of `session` captured at `seconds` local time, with a place.
    async fn taken(app: &TestApp, session: &Session, seconds: i64) -> Uuid {
        let id = asset(app, session).await;
        app.sql(
            "INSERT INTO places (id, city, region, country, latitude, longitude) \
             VALUES (1, 'Secret Town', 'Secret Region', 'CH', 47.5, 7.5) ON CONFLICT DO NOTHING",
            [],
        )
        .await;
        app.sql(
            "UPDATE assets SET captured_local = ?1, captured_nanos = 0, captured_offset = 3600, capture_source = 'gps', \
             caption = 'Secret caption', latitude = 47.5, longitude = 7.5, place_id = 1, place_checked = 1, width = 4, \
             height = 3 WHERE id = ?2",
            (seconds, id.to_string()),
        )
        .await;
        id
    }

    #[tokio::test]
    async fn a_visitor_sees_the_album_in_its_order_and_nothing_private() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (late, early) = (taken(&app, &anna, 2_000_000_000).await, taken(&app, &anna, 1_000_000_000).await);
        app.sql(
            "INSERT INTO people (id, library_id, name, created_at, seq) \
             SELECT '5ec2e700-0000-7000-8000-000000000001', library_id, 'Secret Name', 0, 1 FROM assets WHERE id = ?1",
            [early.to_string()],
        )
        .await;
        app.sql(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               person_id, created_at, seq) \
             SELECT '5ec2e700-0000-7000-8000-000000000002', id, library_id, 0, 0, 1, 1, 1, 1, 1, 'm', \
               '5ec2e700-0000-7000-8000-000000000001', 0, 1 FROM assets WHERE id = ?1",
            [early.to_string()],
        )
        .await;
        app.sql(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               drawn, person_id, by_hand, created_at, seq) \
             SELECT '5ec2e700-0000-7000-8000-000000000003', id, library_id, 0, 0, 1, 1, 0, 0, 0, '', 1, \
               '5ec2e700-0000-7000-8000-000000000001', 1, 0, 1 FROM assets WHERE id = ?1",
            [late.to_string()],
        )
        .await;
        let album = album(&app, &anna, &[late, early]).await;
        let (_, token) = link(&app, &anna, album, &json!({})).await;

        let shown = get(&app, &format!("/api/public/links/{token}")).await;

        assert_eq!(shown.status, StatusCode::OK);
        assert_eq!(shown.json(), json!({ "title": "Summer", "assetCount": 2, "allowDownloads": false }));
        assert_eq!(shown.headers["x-robots-tag"], "noindex");
        assert_eq!(shown.headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(shown.headers[header::CACHE_CONTROL], "no-store");
        let page = get(&app, &format!("/api/public/links/{token}/assets")).await.json();
        assert_eq!((ids(&page), &page["hasMore"]), (vec![json!(early), json!(late)], &json!(false)));
        let first = page["assets"][0].as_object().expect("an asset");
        let fields: BTreeSet<&str> = first.keys().map(String::as_str).collect();
        assert_eq!(
            fields,
            BTreeSet::from(["id", "kind", "capturedLocal", "width", "height", "durationMs", "livePhoto", "thumbhash"])
        );
        assert_eq!(first["capturedLocal"], "2001-09-09T01:46:40.000000000");
        let body = String::from_utf8_lossy(&shown.body).into_owned() + &page.to_string();
        for private in
            ["Secret caption", "Secret Name", "5ec2e700", "Secret Town", "Secret Region", "47.5", &anna.id, "3600"]
        {
            assert!(!body.contains(private), "{private} shows");
        }
        let paged = get(&app, &format!("/api/public/links/{token}/assets?limit=1&offset=1")).await.json();
        assert_eq!((ids(&paged), &paged["hasMore"]), (vec![json!(late)], &json!(false)));
        let invalid = get(&app, &format!("/api/public/links/{token}/assets?limit=0")).await;
        assert_eq!(error(&invalid), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }

    #[tokio::test]
    async fn the_link_follows_the_album_and_what_its_owner_sees() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (kept, trashed, removed, bens) =
            (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &ben).await);
        move_to(&app, &ben, &[bens], "shared").await;
        let album = album(&app, &anna, &[kept, trashed, removed, bens]).await;
        let (_, token) = link(&app, &anna, album, &json!({})).await;
        assert_eq!(shown(&app, &token).await.len(), 4);
        let later = asset(&app, &anna).await;

        command(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;
        command(&app, &anna, &json!({ "type": "removeFromAlbum", "albumId": album, "assetIds": [removed] })).await;
        move_to(&app, &ben, &[bens], "personal").await;
        command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [later] })).await;

        assert_eq!(shown(&app, &token).await, [json!(kept), json!(later)]);
        assert_eq!(get(&app, &format!("/api/public/links/{token}")).await.json()["assetCount"], 2);
        for gone in [trashed, removed, bens] {
            derived(&app, gone, Rendition::Thumbnail);
            let response = get(&app, &format!("/api/public/links/{token}/assets/{gone}/thumbnail")).await;
            assert_eq!(error(&response), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        }
    }

    #[tokio::test]
    async fn only_the_albums_assets_come_through_a_link() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let (inside, outside, bens) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &ben).await);
        let annas = album(&app, &anna, &[inside]).await;
        let bens_album = album(&app, &ben, &[bens]).await;
        let (_, token) = link(&app, &anna, annas, &json!({ "allowDownloads": true })).await;
        link(&app, &ben, bens_album, &json!({})).await;
        for id in [inside, outside, bens] {
            derived(&app, id, Rendition::Thumbnail);
            derived(&app, id, Rendition::Preview);
        }

        for rendition in ["thumbnail", "preview"] {
            let response = get(&app, &format!("/api/public/links/{token}/assets/{inside}/{rendition}")).await;
            assert_eq!(response.status, StatusCode::OK);
            assert_eq!(response.body, "jpeg bytes");
            assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
            assert_eq!(response.headers["x-robots-tag"], "noindex");
            assert_eq!(response.headers[header::REFERRER_POLICY], "no-referrer");
        }
        for other in [outside, bens, Uuid::now_v7()] {
            for media in ["thumbnail", "preview", "video?codecs=h264", "original"] {
                let response = get(&app, &format!("/api/public/links/{token}/assets/{other}/{media}")).await;
                assert_eq!(error(&response), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()), "{media}");
            }
        }
        let malformed = get(&app, &format!("/api/public/links/{token}/assets/not-a-uuid/thumbnail")).await;
        assert_eq!(error(&malformed), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }

    #[tokio::test]
    async fn unknown_expired_revoked_and_disabled_links_answer_alike() {
        let app = TestApp::new();
        let admin = app.sign_up("root", true).await;
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let annas = album(&app, &anna, &[]).await;
        let (expired, revoked) =
            (link(&app, &anna, annas, &json!({})).await, link(&app, &anna, annas, &json!({})).await);
        let bens = album(&app, &ben, &[]).await;
        let (_, disabled) = link(&app, &ben, bens, &json!({})).await;
        app.sql("UPDATE album_links SET expires_at = 1 WHERE id = ?1", [expired.0.to_string()]).await;
        let revoke =
            request(Method::DELETE, &format!("/api/albums/{annas}/links/{}", revoked.0)).session(&anna).empty();
        assert_eq!(app.send(revoke).await.status, StatusCode::NO_CONTENT);
        let disable = request(Method::PATCH, &format!("/api/admin/users/{}", ben.id))
            .session(&admin)
            .json(&json!({ "disabled": true }));
        assert_eq!(app.send(disable).await.status, StatusCode::OK);
        let unknown = crate::auth::token::Token::generate().expect("token");

        for token in [unknown.as_str(), "short", &expired.1, &revoked.1, &disabled] {
            for path in ["", "/assets", &format!("/assets/{}/thumbnail", Uuid::now_v7())] {
                let response = get(&app, &format!("/api/public/links/{token}{path}")).await;
                assert_eq!(error(&response), (StatusCode::NOT_FOUND, "link_not_found".to_owned()), "{token}{path}");
                assert_eq!(response.headers["x-robots-tag"], "noindex");
            }
        }
    }

    #[tokio::test]
    async fn guessing_tokens_is_throttled_per_address() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let shown = asset(&app, &anna).await;
        let album = album(&app, &anna, &[shown]).await;
        let (_, token) = link(&app, &anna, album, &json!({})).await;
        derived(&app, shown, Rendition::Thumbnail);
        let from = |address: [u8; 4], token: &str| {
            request(Method::GET, &format!("/api/public/links/{token}/assets/{shown}/thumbnail")).from(address).empty()
        };
        for _ in 0..100 {
            assert_eq!(app.send(from([10, 0, 0, 1], &token)).await.status, StatusCode::OK, "visits count nothing");
        }

        for _ in 0..=20 {
            let guess = crate::auth::token::Token::generate().expect("token");
            assert_eq!(app.send(from([10, 0, 0, 2], guess.as_str())).await.status, StatusCode::NOT_FOUND);
        }

        let blocked = app.send(from([10, 0, 0, 2], &token)).await;
        assert_eq!(error(&blocked), (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts".to_owned()));
        assert!(blocked.headers.contains_key(header::RETRY_AFTER));
        assert_eq!(app.send(from([10, 0, 0, 1], &token)).await.status, StatusCode::OK, "another address");
    }

    #[tokio::test]
    async fn a_password_keeps_a_link_closed_until_it_is_entered() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let shown = asset(&app, &anna).await;
        let annas = album(&app, &anna, &[shown]).await;
        let (id, token) = link(&app, &anna, annas, &json!({ "password": "a long secret" })).await;
        let (_, other) = link(&app, &anna, annas, &json!({ "password": "a long secret" })).await;
        derived(&app, shown, Rendition::Thumbnail);
        let required = (StatusCode::UNAUTHORIZED, "link_password_required".to_owned());
        let album_uri = format!("/api/public/links/{token}");
        let thumbnail = format!("/api/public/links/{token}/assets/{shown}/thumbnail");

        assert_eq!(error(&get(&app, &album_uri).await), required);
        assert_eq!(error(&get(&app, &thumbnail).await), required);
        assert_eq!(
            error(&unlock(&app, &token, "a wrong secret", [10, 0, 0, 1]).await),
            (StatusCode::UNAUTHORIZED, "wrong_link_password".to_owned())
        );
        assert_eq!(
            error(&unlock(&app, &token, "short", [10, 0, 0, 1]).await),
            (StatusCode::UNAUTHORIZED, "wrong_link_password".to_owned())
        );
        let unlocked = unlock(&app, &token, "a long secret", [10, 0, 0, 1]).await;

        assert_eq!(unlocked.status, StatusCode::NO_CONTENT);
        let set_cookie = unlocked.headers[header::SET_COOKIE].to_str().expect("ASCII");
        let (cookie, attributes) = set_cookie.split_once("; ").expect("attributes");
        assert!(cookie.starts_with("elea_link="));
        assert_eq!(attributes, format!("Path=/api/public/links/{token}; HttpOnly; SameSite=Strict; Max-Age=43200"));
        assert_eq!(get_with(&app, &album_uri, cookie).await.status, StatusCode::OK);
        assert_eq!(get_with(&app, &thumbnail, &format!("theme=dark; {cookie}")).await.status, StatusCode::OK);
        assert_eq!(
            error(&get_with(&app, &format!("/api/public/links/{other}"), cookie).await),
            required,
            "one link only"
        );
        assert_eq!(error(&get_with(&app, &album_uri, "elea_link=garbage").await), required);

        app.sql("UPDATE album_link_grants SET expires_at = 1", []).await;
        assert_eq!(error(&get_with(&app, &album_uri, cookie).await), required, "a grant runs out");
        let cookie = unlock(&app, &token, "a long secret", [10, 0, 0, 1]).await.headers[header::SET_COOKIE]
            .to_str()
            .expect("ASCII")
            .split(';')
            .next()
            .expect("a cookie")
            .to_owned();
        assert_eq!(app.query_i64("SELECT count(*) FROM album_link_grants", []).await, 1, "the old grant is gone");
        assert_eq!(update(&app, &anna, annas, id, &json!({ "password": "a new secret" })).await.status, StatusCode::OK);
        assert_eq!(error(&get_with(&app, &album_uri, &cookie).await), required, "a new password asks again");
        assert_eq!(update(&app, &anna, annas, id, &json!({ "password": null })).await.status, StatusCode::OK);
        assert_eq!(get(&app, &album_uri).await.status, StatusCode::OK, "no password, no question");
        assert_eq!(unlock(&app, &token, "anything at all", [10, 0, 0, 1]).await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn entering_passwords_is_throttled_and_must_come_from_the_page() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let annas = album(&app, &anna, &[]).await;
        let (_, token) = link(&app, &anna, annas, &json!({ "password": "a long secret" })).await;

        for _ in 0..6 {
            assert_eq!(unlock(&app, &token, "a wrong secret", [10, 0, 0, 1]).await.status, StatusCode::UNAUTHORIZED);
        }

        let blocked = unlock(&app, &token, "a long secret", [10, 0, 0, 2]).await;
        assert_eq!(error(&blocked), (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts".to_owned()));
        assert!(blocked.headers.contains_key(header::RETRY_AFTER));
        assert!(!blocked.headers.contains_key(header::SET_COOKIE));
        let foreign = app
            .send(
                request(Method::POST, &format!("/api/public/links/{token}/unlock"))
                    .header(header::ORIGIN, "https://evil.example")
                    .json(&json!({ "password": "a long secret" })),
            )
            .await;
        assert_eq!(error(&foreign), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM album_link_grants", []).await, 0);
    }

    #[tokio::test]
    async fn originals_come_only_when_the_owner_allows_downloads() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let shown = asset(&app, &anna).await;
        let annas = album(&app, &anna, &[shown]).await;
        let (id, token) = link(&app, &anna, annas, &json!({})).await;
        app.sql("UPDATE resources SET original_filename = 'IMG_0001.JPG', mime_type = 'image/jpeg'", []).await;
        let original = app.state().storage().original_path("a".repeat(64).parse().expect("a hash"));
        std::fs::create_dir_all(original.parent().expect("parent")).expect("directory");
        std::fs::write(&original, b"jpeg").expect("original");
        let uri = format!("/api/public/links/{token}/assets/{shown}/original");

        let refused = get(&app, &uri).await;
        assert_eq!(error(&refused), (StatusCode::FORBIDDEN, "downloads_not_allowed".to_owned()));

        assert_eq!(update(&app, &anna, annas, id, &json!({ "allowDownloads": true })).await.status, StatusCode::OK);
        let response = get(&app, &uri).await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body, "jpeg");
        assert_eq!(response.headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(response.headers[header::CONTENT_DISPOSITION], format!("attachment; filename=\"{shown}.jpg\""));
        assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(response.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
        assert_eq!(get(&app, &format!("/api/public/links/{token}")).await.json()["allowDownloads"], true);
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [shown] })).await;
        assert_eq!(error(&get(&app, &uri).await), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    }

    #[tokio::test]
    async fn a_visitor_plays_videos_and_live_photos() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, device) = app.device("anna").await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
        let live = app.live_photo(&device).await;
        let motion = fixtures::motion_photo(dir.path(), "b.jpg", 9).0;
        let motion = app.upload(&anna, "photo", &motion).await;
        let still = asset(&app, &anna).await;
        let annas = album(&app, &anna, &[video, live, motion, still]).await;
        let (_, token) = link(&app, &anna, annas, &json!({})).await;

        let page = get(&app, &format!("/api/public/links/{token}/assets")).await.json();
        let live_photo = |id: Uuid| {
            page["assets"].as_array().expect("assets").iter().find(|asset| asset["id"] == json!(id)).expect("shown")
                ["livePhoto"]
                .clone()
        };
        assert_eq!([video, live, motion, still].map(live_photo), [false, true, true, false].map(|live| json!(live)));
        for playing in [video, live, motion] {
            let response = get(&app, &format!("/api/public/links/{token}/assets/{playing}/video?codecs=h264")).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
            assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
        }
        let photo = get(&app, &format!("/api/public/links/{token}/assets/{still}/video?codecs=h264")).await;
        assert_eq!(error(&photo), (StatusCode::NOT_FOUND, "video_not_found".to_owned()));
    }

    #[test]
    fn a_download_keeps_only_a_plain_extension() {
        let id = Uuid::nil();

        for (filename, expected) in [
            (Some("IMG_0001.HEIC"), format!("{id}.heic")),
            (Some("holiday.photo.jpeg"), format!("{id}.jpeg")),
            (Some("no extension"), id.to_string()),
            (Some("evil.\"x"), id.to_string()),
            (Some("long.abcdefghi"), id.to_string()),
            (None, id.to_string()),
        ] {
            assert_eq!(super::attachment(id, filename), format!("attachment; filename=\"{expected}\""), "{filename:?}");
        }
    }
}
