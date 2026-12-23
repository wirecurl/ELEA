use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::ErrorBody;

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::Path;
use crate::state::AppState;
use crate::tiles::Tile;

#[utoipa::path(
    get,
    operation_id = "map_tile",
    path = "/api/map/tiles/{z}/{x}/{y}",
    tag = "map",
    security(("session" = []), ("device" = [])),
    params(
        ("z" = u8, Path, description = "The zoom level, 0 to 19"),
        ("x" = u32, Path, description = "The column, below 2 to the power of `z`"),
        ("y" = u32, Path, description = "The row, below 2 to the power of `z`"),
    ),
    responses(
        (status = OK, description = "The tile of OpenStreetMap's standard map, a 256 x 256 PNG, fetched through the server so the browser never asks OpenStreetMap", content_type = "image/png"),
        (status = BAD_REQUEST, description = "`invalid_request`: no such tile", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`map_unavailable`: the tile server cannot be reached and no copy is cached", body = ErrorBody),
    )
)]
pub(super) async fn tile(
    State(state): State<AppState>,
    _auth: Auth,
    Path((z, x, y)): Path<(u8, u32, u32)>,
) -> Result<Response, Error> {
    let tile = Tile::new(z, x, y).ok_or_else(|| Error::invalid_request("no such tile"))?;
    let png = state.tiles().get(tile).await.map_err(|failure| {
        tracing::warn!(error = %failure, "cannot serve a map tile");
        Error::client(StatusCode::BAD_GATEWAY, "map_unavailable", "the map tiles cannot be loaded")
    })?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("image/png")),
        (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400")),
    ];
    Ok((headers, png).into_response())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use axum::http::{Method, StatusCode, header};
    use tokio::sync::{Semaphore, mpsc};
    use wiremock::matchers::{header_exists, header_regex, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use crate::testing::{Session, TestApp, TestResponse, request};

    const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

    fn png(body: &str) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_raw(body.as_bytes().to_vec(), "image/png")
    }

    async fn tile(app: &TestApp, session: &Session, z: u32, x: u32, y: u32) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/map/tiles/{z}/{x}/{y}")).session(session).empty()).await
    }

    fn cached(app: &TestApp, z: u32, x: u32, y: u32) -> PathBuf {
        app.state().derived().map_tiles_dir().join(format!("{z}/{x}/{y}.png"))
    }

    /// Puts a copy of the tile into the cache, fetched `age` ago.
    fn cache(app: &TestApp, z: u32, x: u32, y: u32, body: &str, age: Duration) {
        let path = cached(app, z, x, y);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, body).expect("tile");
        let file = std::fs::File::options().append(true).open(&path).expect("open");
        file.set_modified(SystemTime::now().checked_sub(age).expect("after the epoch")).expect("time");
    }

    fn age(path: &PathBuf) -> Duration {
        let modified = std::fs::metadata(path).and_then(|metadata| metadata.modified()).expect("modified");
        modified.elapsed().unwrap_or_default()
    }

    #[tokio::test]
    async fn fetches_a_tile_once_as_the_app_and_serves_it_from_the_cache() {
        let upstream = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/3/2/1.png"))
            .and(header_regex("user-agent", r"^Elea/\d+\.\d+\.\d+ \(self-hosted photo library\)$"))
            .respond_with(png("tile 3/2/1"))
            .expect(1)
            .mount(&upstream)
            .await;
        let app = TestApp::with_tile_server(&upstream.uri(), 1024 * 1024);
        let anna = app.sign_up("anna", false).await;

        let first = tile(&app, &anna, 3, 2, 1).await;
        let again = tile(&app, &anna, 3, 2, 1).await;

        for response in [&first, &again] {
            assert_eq!(response.status, StatusCode::OK);
            assert_eq!(response.body, "tile 3/2/1");
            assert_eq!(response.headers[header::CONTENT_TYPE], "image/png");
            assert_eq!(response.headers[header::CACHE_CONTROL], "private, max-age=86400");
        }
        assert_eq!(std::fs::read_to_string(cached(&app, 3, 2, 1)).expect("cached"), "tile 3/2/1");
    }

    #[tokio::test]
    async fn the_corners_of_the_world_exist_and_nothing_beyond_them() {
        let upstream = MockServer::start().await;
        Mock::given(method("GET")).respond_with(png("tile")).expect(3).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), 1024 * 1024);
        let anna = app.sign_up("anna", false).await;
        let last = (1 << 19) - 1;

        for (z, x, y) in [(0, 0, 0), (1, 1, 1), (19, last, last)] {
            assert_eq!(tile(&app, &anna, z, x, y).await.status, StatusCode::OK, "{z}/{x}/{y}");
        }
        for uri in [
            "/api/map/tiles/20/0/0",
            "/api/map/tiles/0/1/0",
            "/api/map/tiles/0/0/1",
            "/api/map/tiles/19/524288/0",
            "/api/map/tiles/256/0/0",
            "/api/map/tiles/-1/0/0",
            "/api/map/tiles/1/0/0.png",
            "/api/map/tiles/a/b/c",
        ] {
            let response = app.send(request(Method::GET, uri).session(&anna).empty()).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{uri}"
            );
        }
    }

    #[tokio::test]
    async fn only_signed_in_users_and_their_apps_get_tiles() {
        let upstream = MockServer::start().await;
        Mock::given(method("GET")).respond_with(png("tile")).expect(1).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), 1024 * 1024);
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        let anonymous = app.send(request(Method::GET, "/api/map/tiles/1/0/0").empty()).await;
        let visitor =
            app.send(request(Method::GET, "/api/map/tiles/1/0/0").header("cookie", "elea_link=x").empty()).await;
        let device = app.send(request(Method::GET, "/api/map/tiles/1/0/0").bearer(&token).empty()).await;

        assert_eq!((anonymous.status, anonymous.error()), (StatusCode::UNAUTHORIZED, "unauthenticated".to_owned()));
        assert_eq!(visitor.status, StatusCode::UNAUTHORIZED);
        assert_eq!(device.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn revalidates_a_tile_after_a_week_and_takes_a_newer_one() {
        let upstream = MockServer::start().await;
        Mock::given(path("/2/1/1.png"))
            .and(header_regex("if-modified-since", r"^[A-Z][a-z]{2}, \d{2} [A-Z][a-z]{2} \d{4} \d{2}:\d{2}:\d{2} GMT$"))
            .respond_with(ResponseTemplate::new(304))
            .expect(1)
            .mount(&upstream)
            .await;
        Mock::given(path("/2/1/2.png"))
            .and(header_exists("if-modified-since"))
            .respond_with(png("new"))
            .expect(1)
            .mount(&upstream)
            .await;
        let app = TestApp::with_tile_server(&upstream.uri(), 1024 * 1024);
        let anna = app.sign_up("anna", false).await;
        cache(&app, 2, 1, 0, "fresh", Duration::from_secs(WEEK.as_secs() - 60));
        cache(&app, 2, 1, 1, "unchanged", WEEK + Duration::from_secs(60));
        cache(&app, 2, 1, 2, "old", WEEK + Duration::from_secs(60));

        assert_eq!(tile(&app, &anna, 2, 1, 0).await.body, "fresh");
        assert_eq!(tile(&app, &anna, 2, 1, 1).await.body, "unchanged");
        assert_eq!(tile(&app, &anna, 2, 1, 2).await.body, "new");

        assert!(age(&cached(&app, 2, 1, 1)) < Duration::from_secs(60), "confirmed, so fresh again");
        assert_eq!(std::fs::read_to_string(cached(&app, 2, 1, 2)).expect("cached"), "new");
    }

    #[tokio::test]
    async fn serves_a_stale_copy_while_the_tile_server_fails_and_nothing_without_one() {
        let upstream = MockServer::start().await;
        Mock::given(path("/1/0/0.png")).respond_with(ResponseTemplate::new(503)).mount(&upstream).await;
        Mock::given(path("/1/0/1.png"))
            .respond_with(ResponseTemplate::new(200).set_body_raw("<p>", "text/html"))
            .mount(&upstream)
            .await;
        Mock::given(path("/1/1/0.png")).respond_with(png(&"x".repeat(1024 * 1024 + 1))).mount(&upstream).await;
        Mock::given(path("/1/1/1.png"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/1/0/0.png"))
            .mount(&upstream)
            .await;
        let app = TestApp::with_tile_server(&upstream.uri(), 1024 * 1024);
        let anna = app.sign_up("anna", false).await;

        for (x, y) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let response = tile(&app, &anna, 1, x, y).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_GATEWAY, "map_unavailable".to_owned()));
            assert!(!cached(&app, 1, x, y).exists(), "1/{x}/{y}");
        }
        cache(&app, 1, 0, 0, "stale", 2 * WEEK);
        let stale = tile(&app, &anna, 1, 0, 0).await;
        assert_eq!((stale.status, stale.body.as_ref()), (StatusCode::OK, b"stale".as_slice()));
    }

    #[tokio::test]
    async fn asks_the_tile_server_for_a_few_tiles_at_a_time() {
        let answers = Arc::new(Semaphore::new(0));
        let (ask, mut asked) = mpsc::unbounded_channel();
        let upstream = axum::Router::new().fallback({
            let answers = Arc::clone(&answers);
            async move || {
                ask.send(()).expect("the test listens");
                answers.acquire().await.expect("open").forget();
                ([(header::CONTENT_TYPE, "image/png")], "tile")
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = format!("http://{}", listener.local_addr().expect("address"));
        tokio::spawn(axum::serve(listener, upstream).into_future());
        let app = Arc::new(TestApp::with_tile_server(&address, 1024 * 1024));
        let anna = app.sign_up("anna", false).await;

        let requests: Vec<_> = (0..10)
            .map(|x| {
                let (app, anna) = (Arc::clone(&app), anna.clone());
                tokio::spawn(async move { tile(&app, &anna, 4, x, 0).await.status })
            })
            .collect();
        for _ in 0..4 {
            asked.recv().await.expect("asked for");
        }
        assert!(tokio::time::timeout(Duration::from_millis(300), asked.recv()).await.is_err(), "a fifth has to wait");

        answers.add_permits(10);
        for request in requests {
            assert_eq!(request.await.expect("served"), StatusCode::OK);
        }
        assert_eq!(asked.len(), 6, "the rest, each once");
    }

    #[tokio::test]
    async fn keeps_the_cache_within_its_size_forgetting_the_least_recently_served_first() {
        let upstream = MockServer::start().await;
        Mock::given(method("GET")).respond_with(png(&"t".repeat(100))).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), 300);
        let anna = app.sign_up("anna", false).await;

        for x in 0..3 {
            tile(&app, &anna, 2, x, 0).await;
        }
        // Served again, so the first is no longer the least recently served.
        tile(&app, &anna, 2, 0, 0).await;
        tile(&app, &anna, 2, 3, 0).await;

        let kept: Vec<bool> = (0..4).map(|x| cached(&app, 2, x, 0).exists()).collect();
        assert_eq!(kept, [true, false, false, true]);
        assert_eq!(upstream.received_requests().await.map(|received| received.len()), Some(4));
        assert_eq!(tile(&app, &anna, 2, 1, 0).await.status, StatusCode::OK, "fetched again");
    }
}
