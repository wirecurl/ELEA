//! The built web app. Vite puts content-hashed files under `assets/`, which may be cached for good; everything else,
//! `index.html` above all, is revalidated so a new release shows up at once. The build puts a file packed with gzip beside
//! those worth it, and whoever takes gzip gets that.

use std::path::Path;

use axum::Router;
use axum::http::{HeaderValue, header};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::state::AppState;

pub(super) fn router(web_dir: &Path) -> Router<AppState> {
    let assets = ServeDir::new(web_dir.join("assets")).precompressed_gzip();
    let index = ServeFile::new(web_dir.join("index.html")).precompressed_gzip();
    // Paths the server does not know are routes of the web app, which `index.html` resolves.
    let app = ServeDir::new(web_dir).precompressed_gzip().fallback(index.clone());
    // The page of an album link carries its token in the address.
    let link_page = Router::new()
        .route_service("/s/{*rest}", index)
        .layer(super::public::noindex())
        .layer(super::public::no_referrer());
    Router::new()
        .nest_service("/assets", assets)
        .layer(cache_control("public, max-age=31536000, immutable"))
        .merge(link_page)
        .fallback_service(app)
        .layer(cache_control("no-cache"))
        // `ServeDir` leaves it out of a 304, where a cache needs it as well.
        .layer(SetResponseHeaderLayer::if_not_present(header::VARY, HeaderValue::from_static("accept-encoding")))
}

fn cache_control(value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static(value))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use axum::http::{Method, StatusCode, header};
    use flate2::Compression;
    use flate2::read::GzDecoder;
    use flate2::write::GzEncoder;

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

    /// The app with its page and a script packed beside the plain ones, as the build leaves them.
    fn packed_app() -> (tempfile::TempDir, TestApp) {
        let (web, app) = app();
        for name in ["index.html", "assets/index-C_SLIGa2.js"] {
            let plain = std::fs::read(web.path().join(name)).expect("file");
            let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&plain).expect("gzip");
            std::fs::write(web.path().join(format!("{name}.gz")), encoder.finish().expect("gzip"))
                .expect("packed file");
        }
        (web, app)
    }

    #[tokio::test]
    async fn serves_the_packed_file_to_who_takes_it_and_the_plain_one_to_others() {
        let (web, app) = packed_app();

        for (uri, name, media_type, caching) in [
            ("/", "index.html", "text/html", "no-cache"),
            ("/albums", "index.html", "text/html", "no-cache"),
            ("/s/some-token", "index.html", "text/html", "no-cache"),
            (
                "/assets/index-C_SLIGa2.js",
                "assets/index-C_SLIGa2.js",
                "text/javascript",
                "public, max-age=31536000, immutable",
            ),
        ] {
            let plain = std::fs::read(web.path().join(name)).expect("file");
            for accepted in ["gzip", "gzip, deflate, br, zstd", "br;q=1.0, gzip;q=0.5"] {
                let packed = app.send(request(Method::GET, uri).header("accept-encoding", accepted).empty()).await;

                assert_eq!(packed.status, StatusCode::OK, "{uri}");
                assert_eq!(packed.headers[header::CONTENT_ENCODING], "gzip", "{uri} {accepted}");
                assert_eq!(packed.headers[header::VARY], "accept-encoding", "{uri}");
                assert_eq!(packed.headers[header::CONTENT_TYPE], media_type, "{uri}");
                assert_eq!(packed.headers[header::CACHE_CONTROL], caching, "{uri}");
                let mut unpacked = Vec::new();
                GzDecoder::new(&packed.body[..]).read_to_end(&mut unpacked).expect("gzip");
                assert_eq!(unpacked, plain, "{uri}");
            }
            for accepted in [None, Some("identity"), Some("br"), Some("gzip;q=0")] {
                let asked = request(Method::GET, uri);
                let asked =
                    if let Some(accepted) = accepted { asked.header("accept-encoding", accepted) } else { asked };
                let answer = app.send(asked.empty()).await;

                assert_eq!(answer.status, StatusCode::OK, "{uri}");
                assert!(!answer.headers.contains_key(header::CONTENT_ENCODING), "{uri} {accepted:?}");
                assert_eq!(answer.headers[header::VARY], "accept-encoding", "{uri}");
                assert_eq!(answer.headers[header::CONTENT_TYPE], media_type, "{uri}");
                assert_eq!(answer.body, plain, "{uri}");
            }
        }
    }

    #[tokio::test]
    async fn serves_a_file_that_was_not_packed_as_it_is() {
        let (_web, app) = packed_app();

        let icon = app.send(request(Method::GET, "/favicon.svg").header("accept-encoding", "gzip").empty()).await;

        assert_eq!((icon.status, &icon.body[..]), (StatusCode::OK, &b"<svg/>"[..]));
        assert!(!icon.headers.contains_key(header::CONTENT_ENCODING));
        assert_eq!(icon.headers[header::CONTENT_TYPE], "image/svg+xml");
    }

    #[tokio::test]
    async fn revalidates_the_index_packed_and_plain_until_a_release_changes_it() {
        let (web, app) = packed_app();
        let ask = async |accepted: &str, tag: Option<&str>| {
            let asked = request(Method::GET, "/").header("accept-encoding", accepted);
            let asked = if let Some(tag) = tag { asked.header("if-none-match", tag) } else { asked };
            app.send(asked.empty()).await
        };
        let tag_of =
            async |accepted: &str| ask(accepted, None).await.headers[header::ETAG].to_str().expect("ASCII").to_owned();
        let (packed, plain) = (tag_of("gzip").await, tag_of("identity").await);
        assert_ne!(packed, plain);

        for (accepted, tag) in [("gzip", &packed), ("identity", &plain)] {
            let same = ask(accepted, Some(tag)).await;
            assert_eq!((same.status, same.body.len()), (StatusCode::NOT_MODIFIED, 0), "{accepted}");
            assert_eq!(same.headers[header::ETAG], tag.as_str());
            assert_eq!(same.headers[header::VARY], "accept-encoding");
            assert_eq!(same.headers[header::CACHE_CONTROL], "no-cache");
        }
        assert_eq!(ask("gzip", Some(&plain)).await.status, StatusCode::OK);

        for name in ["index.html", "index.html.gz"] {
            std::fs::write(web.path().join(name), "the next release").expect("index");
        }
        for (accepted, tag) in [("gzip", &packed), ("identity", &plain)] {
            let next = ask(accepted, Some(tag)).await;
            assert_eq!((next.status, &next.body[..]), (StatusCode::OK, &b"the next release"[..]), "{accepted}");
        }
    }

    #[tokio::test]
    async fn a_range_is_one_of_the_file_that_is_sent() {
        let (web, app) = packed_app();
        let uri = "/assets/index-C_SLIGa2.js";

        for (accepted, name) in [("gzip", "assets/index-C_SLIGa2.js.gz"), ("identity", "assets/index-C_SLIGa2.js")] {
            let file = std::fs::read(web.path().join(name)).expect("file");
            let asked = request(Method::GET, uri).header("accept-encoding", accepted).header("range", "bytes=2-5");
            let part = app.send(asked.empty()).await;

            assert_eq!(part.status, StatusCode::PARTIAL_CONTENT, "{accepted}");
            assert_eq!(part.body, file[2..=5], "{accepted}");
            assert_eq!(part.headers[header::CONTENT_RANGE], format!("bytes 2-5/{}", file.len()).as_str());
            assert_eq!(part.headers.contains_key(header::CONTENT_ENCODING), accepted == "gzip");
        }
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
