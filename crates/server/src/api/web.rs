//! The built web app. Vite puts content-hashed files under `assets/`, which may be cached for good; everything else,
//! `index.html` above all, is revalidated so a new release shows up at once.

use std::path::Path;

use axum::Router;
use axum::http::{HeaderValue, header};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::state::AppState;

pub(super) fn router(web_dir: &Path) -> Router<AppState> {
    let assets = ServeDir::new(web_dir.join("assets"));
    // Paths the server does not know are routes of the web app, which `index.html` resolves.
    let app = ServeDir::new(web_dir).fallback(ServeFile::new(web_dir.join("index.html")));
    // The page of an album link carries its token in the address.
    let link_page = Router::new()
        .route_service("/s/{*rest}", ServeFile::new(web_dir.join("index.html")))
        .layer(super::public::noindex())
        .layer(super::public::no_referrer());
    Router::new()
        .nest_service("/assets", assets)
        .layer(cache_control("public, max-age=31536000, immutable"))
        .merge(link_page)
        .fallback_service(app)
        .layer(cache_control("no-cache"))
}

fn cache_control(value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static(value))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode, header};

    use crate::testing::{TestApp, request};

    fn app() -> (tempfile::TempDir, TestApp) {
        let web = tempfile::tempdir().expect("temporary directory");
        std::fs::create_dir(web.path().join("assets")).expect("assets");
        std::fs::write(web.path().join("index.html"), "<!doctype html><title>Elea</title>").expect("index");
        std::fs::write(web.path().join("favicon.svg"), "<svg/>").expect("icon");
        std::fs::write(web.path().join("assets/index-C_SLIGa2.js"), "console.log(1)").expect("asset");
        let dir = web.path().to_owned();
        (web, TestApp::with(move |config| config.web_dir = Some(dir)))
    }

    #[tokio::test]
    async fn serves_the_index_for_the_root_and_unknown_paths_without_caching_it() {
        let (_web, app) = app();

        for uri in ["/", "/invite/some-token", "/settings/devices"] {
            let response = app.send(request(Method::GET, uri).empty()).await;

            assert_eq!(response.status, StatusCode::OK, "{uri}");
            assert_eq!(response.body, "<!doctype html><title>Elea</title>", "{uri}");
            assert_eq!(response.headers[header::CACHE_CONTROL], "no-cache", "{uri}");
        }
    }

    #[tokio::test]
    async fn the_page_of_an_album_link_stays_out_of_search_engines_and_referrers() {
        let (_web, app) = app();

        for uri in ["/s/some-token", "/s/some-token/0190b6a4-0000-7000-8000-000000000000"] {
            let response = app.send(request(Method::GET, uri).empty()).await;

            assert_eq!(response.status, StatusCode::OK, "{uri}");
            assert_eq!(response.body, "<!doctype html><title>Elea</title>", "{uri}");
            assert_eq!(response.headers[header::CACHE_CONTROL], "no-cache", "{uri}");
            assert_eq!(response.headers["x-robots-tag"], "noindex", "{uri}");
            assert_eq!(response.headers[header::REFERRER_POLICY], "no-referrer", "{uri}");
        }
        let other = app.send(request(Method::GET, "/albums").empty()).await;
        assert!(!other.headers.contains_key("x-robots-tag"));
    }

    #[tokio::test]
    async fn serves_other_files_revalidated_and_hashed_assets_for_good() {
        let (_web, app) = app();

        let icon = app.send(request(Method::GET, "/favicon.svg").empty()).await;
        assert_eq!(icon.status, StatusCode::OK);
        assert_eq!(icon.headers[header::CACHE_CONTROL], "no-cache");

        let asset = app.send(request(Method::GET, "/assets/index-C_SLIGa2.js").empty()).await;
        assert_eq!(asset.status, StatusCode::OK);
        assert_eq!(asset.body, "console.log(1)");
        assert_eq!(asset.headers[header::CACHE_CONTROL], "public, max-age=31536000, immutable");
        assert!(asset.headers[header::CONTENT_TYPE].to_str().expect("ASCII").contains("javascript"));
    }

    #[tokio::test]
    async fn a_missing_asset_is_not_found_instead_of_the_index() {
        let (_web, app) = app();

        let response = app.send(request(Method::GET, "/assets/index-OLD.js").empty()).await;

        assert_eq!(response.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn does_not_leave_the_web_directory() {
        let (_web, app) = app();

        let response = app.send(request(Method::GET, "/assets/../../etc/passwd").empty()).await;

        assert_ne!(response.body, std::fs::read("/etc/passwd").unwrap_or_default());
    }

    #[tokio::test]
    async fn api_paths_stay_the_api() {
        let (_web, app) = app();

        let health = app.send(request(Method::GET, "/api/health").empty()).await;
        assert_eq!(health.status, StatusCode::OK);

        for uri in ["/api", "/api/nothing-here", "/api/nothing/here"] {
            let response = app.send(request(Method::GET, uri).empty()).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "not_found".to_owned()), "{uri}");
        }
    }

    #[tokio::test]
    async fn without_a_web_directory_other_paths_are_not_found() {
        let app = TestApp::new();

        let response = app.send(request(Method::GET, "/").empty()).await;

        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "not_found".to_owned()));
    }
}
