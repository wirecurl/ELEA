//! Routes of the HTTP API and the OpenAPI document generated from them.

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware;
use axum::routing::{any, get};
use elea_protocol::Paging;
use elea_protocol::{
    AlbumOrder, CountedAlbums, GuestFileFilter, MapLanguage, MapTheme, TimelineOrder, TimelineScope, TimelineView,
};
use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::auth::SESSION_COOKIE;
use crate::error::Error;
use crate::state::AppState;

pub(crate) use events::Streams;

mod admin;
mod album_links;
mod album_members;
mod album_rules;
mod albums;
mod app_sign_in;
mod assets;
mod clip;
mod codes;
mod collections;
mod commands;
mod contribution_rules;
mod copies;
mod deleted_files;
mod devices;
mod downloads;
mod duplicates;
mod events;
mod exports;
mod fitted;
mod guest_files;
mod guest_uploads;
mod hidden;
mod imports;
mod invitations;
mod libraries;
mod log;
mod map;
mod me;
mod memories;
mod navigation;
mod nearby;
mod notices;
mod oidc;
mod originals;
mod passkeys;
mod people;
mod pins;
mod places;
mod presets;
mod public;
mod search;
mod sensor_light;
mod server;
mod session;
mod shown;
mod subjects;
mod sync;
mod texts;
mod timeline;
mod trash;
mod trims;
mod trips;
mod uploads;
mod users;
mod video;
mod web;

#[cfg(test)]
pub(crate) use album_links::tests::link;
#[cfg(test)]
pub(crate) use album_members::tests::share;
#[cfg(test)]
pub(crate) use albums::tests::{album_assets, albums as listed_albums, ids};
#[cfg(test)]
pub(crate) use assets::tests::{asset, move_to};
#[cfg(test)]
pub(crate) use commands::tests::{command, command_with, shown};
#[cfg(test)]
pub(crate) use commands::trim_tests::{colours, cut, trim, video};
#[cfg(test)]
pub(crate) use guest_uploads::tests::{Party, picture};
#[cfg(test)]
pub(crate) use libraries::tests::{answer, invite, shared_with};
#[cfg(test)]
pub(crate) use notices::tests::{notices, shared_assets};
#[cfg(test)]
pub(crate) use people::tests::{first, photos};

/// The largest JSON body the API accepts. Uploads take the raw body, which this limit does not touch, and stream it
/// with their own limit.
const BODY_LIMIT: usize = 64 * 1024;

/// Schemas only query parameters refer to are not collected from the routes, so they are listed here.
#[derive(OpenApi)]
#[openapi(
    info(title = "Elea", description = "The HTTP API of the Elea photo server."),
    components(schemas(AlbumOrder, CountedAlbums, GuestFileFilter, MapLanguage, MapTheme, TimelineOrder, TimelineScope, TimelineView)),
    modifiers(&Security)
)]
struct ApiDoc;

/// The ways to authenticate that paths refer to in their `security` lists.
struct Security;

impl Modify for Security {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                SESSION_COOKIE,
                "The web session, set by signing in or accepting an invitation",
            ))),
        );
        components.add_security_scheme(
            "device",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .description(Some("The token an app install got from `POST /api/auth/device`"))
                    .build(),
            ),
        );
        components.add_security_scheme(
            "link",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                public::LINK_COOKIE,
                "A visitor of an album link with a password, set by entering it",
            ))),
        );
    }
}

fn import_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(imports::list, imports::create))
        .routes(routes!(imports::folders::list))
        .routes(routes!(admin::import_folder::show, admin::import_folder::update))
        .routes(routes!(imports::show, imports::delete))
        .routes(routes!(imports::scan))
        .routes(routes!(imports::start))
        .routes(routes!(imports::pause))
        .routes(routes!(imports::resume))
        .routes(routes!(imports::cancel))
        .routes(routes!(imports::undo))
        .routes(routes!(imports::report))
        .routes(routes!(imports::files::list, imports::files::add))
        .routes(routes!(imports::files::offset, imports::files::append_to, imports::files::delete))
}

fn admin_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(admin::invitations::create, admin::invitations::list))
        .routes(routes!(admin::invitations::delete))
        .routes(routes!(admin::users::list))
        .routes(routes!(admin::users::update))
        .routes(routes!(admin::settings::show, admin::settings::update))
        .routes(routes!(admin::smart_search::show, admin::smart_search::update))
        .routes(routes!(admin::smart_search::download))
        .routes(routes!(admin::faces::show, admin::faces::update, admin::faces::delete))
        .routes(routes!(admin::faces::download))
        .routes(routes!(
            admin::text_recognition::show,
            admin::text_recognition::update,
            admin::text_recognition::delete
        ))
        .routes(routes!(admin::text_recognition::download))
        .routes(routes!(admin::subjects::show, admin::subjects::update))
        .routes(routes!(admin::subjects::download))
        .routes(routes!(admin::oidc_providers::list, admin::oidc_providers::create))
        .routes(routes!(admin::oidc_providers::update, admin::oidc_providers::delete))
        .routes(routes!(admin::immich_sources::list, admin::immich_sources::create))
        .routes(routes!(admin::immich_sources::show, admin::immich_sources::update, admin::immich_sources::delete))
        .routes(routes!(admin::immich_sources::run))
        .routes(routes!(admin::immich_sources::stop))
        .merge(admin::snapshots::routes())
        .routes(routes!(admin::integrity::show))
        .routes(routes!(admin::storage::show))
        .routes(routes!(admin::jobs::list))
        .routes(routes!(admin::jobs::update))
        .routes(routes!(admin::jobs::run))
        .routes(routes!(admin::jobs::retry))
}

fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(server::health))
        .routes(routes!(server::info))
        .routes(routes!(session::create, session::delete))
        .routes(routes!(devices::create))
        .routes(routes!(app_sign_in::create_device))
        .routes(routes!(app_sign_in::start))
        .routes(routes!(app_sign_in::show, app_sign_in::cancel))
        .routes(routes!(app_sign_in::approve))
        .routes(routes!(oidc::providers))
        .routes(routes!(oidc::start_sign_in))
        .routes(routes!(oidc::callback))
        .routes(routes!(oidc::sign_in_methods))
        .routes(routes!(oidc::start_link, oidc::unlink))
        .routes(routes!(oidc::start_confirmation))
        .routes(routes!(oidc::start_invitation))
        .routes(routes!(me::show))
        .routes(routes!(me::confirm))
        .routes(routes!(passkeys::start_confirmation))
        .routes(routes!(passkeys::confirm))
        .routes(routes!(me::change_password))
        .routes(routes!(passkeys::start_registration))
        .routes(routes!(passkeys::create, passkeys::list))
        .routes(routes!(passkeys::update, passkeys::delete))
        .routes(routes!(passkeys::start_sign_in))
        .routes(routes!(passkeys::sign_in))
        .routes(routes!(users::list))
        .routes(routes!(contribution_rules::show, contribution_rules::replace))
        .routes(routes!(deleted_files::show, deleted_files::forget))
        .routes(routes!(navigation::show, navigation::replace))
        .routes(routes!(notices::list))
        .routes(routes!(notices::mark_seen))
        .routes(routes!(notices::show_settings, notices::replace_settings))
        .routes(routes!(devices::list))
        .routes(routes!(devices::revoke))
        .routes(routes!(devices::report_backup))
        .routes(routes!(devices::set_use))
        .merge(admin_routes())
        .merge(invitations::routes())
        .routes(routes!(libraries::list))
        .routes(routes!(libraries::create_shared, libraries::rename_shared))
        .routes(routes!(libraries::invite, libraries::invitations))
        .routes(routes!(libraries::accept))
        .routes(routes!(libraries::decline))
        .routes(routes!(libraries::leave))
        .routes(routes!(assets::move_assets))
        .routes(routes!(assets::labels))
        .routes(routes!(assets::show))
        .routes(routes!(nearby::nearby))
        .routes(routes!(assets::edits))
        .routes(routes!(trims::history))
        .routes(routes!(trims::download))
        .routes(routes!(fitted::fit))
        .routes(routes!(texts::show))
        .routes(routes!(codes::show))
        .routes(routes!(assets::original))
        .routes(routes!(assets::resource_preview))
        .routes(routes!(assets::unedited))
        .routes(routes!(assets::unedited_preview))
        .merge(sensor_light::routes())
        .routes(routes!(downloads::create))
        .routes(routes!(downloads::fetch))
        .merge(subjects::routes())
        .merge(copies::routes())
        .merge(exports::routes())
        .merge(guest_files::routes())
        .merge(hidden::routes())
        .routes(routes!(assets::thumbnail))
        .routes(routes!(assets::preview))
        .routes(routes!(timeline::buckets))
        .routes(routes!(timeline::month))
        .routes(routes!(timeline::position))
        .routes(routes!(timeline::stack))
        .routes(routes!(memories::list))
        .routes(routes!(memories::assets))
        .routes(routes!(collections::list))
        .routes(routes!(collections::progress))
        .routes(routes!(pins::list))
        .routes(routes!(trips::list))
        .routes(routes!(places::list))
        .routes(routes!(places::search))
        .merge(people::routes())
        .routes(routes!(map::tile))
        .routes(routes!(search::search))
        .routes(routes!(search::progress))
        .routes(routes!(video::video))
        .merge(import_routes())
        .routes(routes!(uploads::upload, uploads::resumable::options))
        .routes(routes!(uploads::resumable::offset, uploads::resumable::append_to, uploads::resumable::cancel))
        .routes(routes!(uploads::check::check))
        .routes(routes!(uploads::confirm::confirm))
        .routes(routes!(commands::apply).layer(DefaultBodyLimit::max(commands::BODY_LIMIT)))
        .routes(routes!(trash::list))
        .routes(routes!(duplicates::list))
        .routes(routes!(duplicates::dismiss))
        .merge(albums::routes())
        .routes(routes!(sync::page).layer(sync::packed()))
        .routes(routes!(events::stream))
        .merge(presets::routes())
        .merge(public::routes())
}

/// The OpenAPI document of the API.
#[must_use]
pub fn openapi() -> utoipa::openapi::OpenApi {
    routes().into_openapi()
}

/// The server's routes: the API with its OpenAPI document at `/api/openapi.json`, and the web app for every other
/// path when `ELEA_WEB_DIR` is set.
pub fn router(state: AppState) -> Router {
    let (router, doc) = routes().split_for_parts();
    let doc = to_json(&doc);
    let not_found = || async { Error::not_found("not_found") };
    let router = router
        .route("/api/openapi.json", get(move || async move { ([(header::CONTENT_TYPE, "application/json")], doc) }))
        .route("/api", any(not_found))
        .route("/api/{*rest}", any(not_found));
    let router = match &state.config().web_dir {
        Some(web_dir) => router.merge(web::router(web_dir)),
        None => router.fallback(not_found),
    };
    router
        .method_not_allowed_fallback(|| async {
            Error::client(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", "method not allowed")
        })
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn(log::request))
        .with_state(state)
}

/// A validated [`Paging`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Window {
    offset: u32,
    limit: u16,
}

impl Window {
    const DEFAULT_LIMIT: u16 = 100;
    const MAX_LIMIT: u16 = 500;

    fn of(paging: Paging) -> Result<Self, Error> {
        let limit = match paging.limit {
            None => Self::DEFAULT_LIMIT,
            Some(limit) => u16::try_from(limit)
                .ok()
                .filter(|limit| (1..=Self::MAX_LIMIT).contains(limit))
                .ok_or_else(|| Error::invalid_request("limit is 1 to 500"))?,
        };
        Ok(Self { offset: paging.offset.unwrap_or(0), limit })
    }
}

/// The `User-Agent` stored with a session, cut to a length that is enough to recognise a browser.
fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::USER_AGENT)?.to_str().ok()?;
    Some(value.chars().take(256).collect())
}

/// The document as it is served and checked in: pretty-printed, ending with a newline.
fn to_json(doc: &utoipa::openapi::OpenApi) -> String {
    match doc.to_pretty_json() {
        Ok(json) => json + "\n",
        // The document consists of strings and maps only, so serialising it cannot fail.
        Err(error) => unreachable!("the OpenAPI document does not serialise: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use axum::http::{Method, StatusCode};

    use super::{openapi, to_json};
    use crate::testing::{TestApp, request};

    const CHECKED_IN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../protocol/openapi.json");

    /// Run with `ELEA_UPDATE_OPENAPI=1` (or `mise run openapi`) to rewrite the checked-in copy.
    #[test]
    fn checked_in_openapi_document_is_current() {
        let current = to_json(&openapi());
        if std::env::var_os("ELEA_UPDATE_OPENAPI").is_some() {
            std::fs::write(CHECKED_IN, &current).expect("write the OpenAPI document");
            return;
        }
        let checked_in = std::fs::read_to_string(Path::new(CHECKED_IN)).unwrap_or_default();
        assert!(checked_in == current, "crates/protocol/openapi.json is stale; regenerate it with `mise run openapi`");
    }

    /// Client generators name their functions and types after operation ids, so two equal ids break them.
    #[test]
    fn every_operation_has_its_own_id() {
        let doc = openapi();
        let operations = doc.paths.paths.values().flat_map(|item| {
            [&item.get, &item.put, &item.post, &item.delete, &item.options, &item.head, &item.patch, &item.trace]
                .into_iter()
                .flatten()
        });
        let mut ids = BTreeSet::new();
        for operation in operations {
            let id = operation.operation_id.clone().unwrap_or_default();
            assert!(!id.is_empty() && ids.insert(id.clone()), "operation id `{id}` is missing or used twice");
        }
    }

    #[tokio::test]
    async fn serves_the_openapi_document() {
        let app = TestApp::new();

        let response = app.send(request(Method::GET, "/api/openapi.json").empty()).await;

        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body, to_json(&openapi()));
    }

    #[tokio::test]
    async fn unknown_routes_and_methods_answer_with_an_error_body() {
        let app = TestApp::new();

        let response = app.send(request(Method::GET, "/api/nothing-here").empty()).await;
        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "not_found".to_owned()));

        let response = app.send(request(Method::POST, "/api/health").empty()).await;
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed".to_owned())
        );
    }
}
