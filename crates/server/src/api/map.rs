use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_map::{Language, Look, Style, Tile};
use elea_protocol::{ErrorBody, MapLanguage, MapTheme};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct TileQuery {
    /// `light` when left out.
    #[serde(default)]
    theme: MapTheme,
    /// `en` when left out.
    #[serde(default)]
    language: MapLanguage,
    /// 2 for dense screens: the same picture with 512 x 512 pixels. 1 when left out.
    #[serde(default = "one")]
    #[param(minimum = 1, maximum = 2, default = 1)]
    scale: u8,
}

fn one() -> u8 {
    1
}

impl TileQuery {
    fn style(&self) -> Result<Style, Error> {
        let look = match self.theme {
            MapTheme::Light => Look::Light,
            MapTheme::Dark => Look::Dark,
        };
        let language = match self.language {
            MapLanguage::English => Language::English,
            MapLanguage::German => Language::German,
        };
        let is_double = match self.scale {
            1 => false,
            2 => true,
            _ => return Err(Error::invalid_request("scale is 1 or 2")),
        };
        Ok(Style { look, language, is_double })
    }
}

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
        TileQuery,
    ),
    responses(
        (status = OK, description = "The tile, a PNG of 256 x 256 pixels, drawn by the server from the vector tiles of OpenFreeMap, so the browser never asks a stranger. Whoever shows it names © OpenMapTiles and © OpenStreetMap", content_type = "image/png"),
        (status = BAD_REQUEST, description = "`invalid_request`: no such tile, theme, language or scale", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`map_unavailable`: the tile server cannot be reached and no copy is cached", body = ErrorBody),
    )
)]
pub(super) async fn tile(
    State(state): State<AppState>,
    _auth: Auth,
    Path((z, x, y)): Path<(u8, u32, u32)>,
    Query(query): Query<TileQuery>,
) -> Result<Response, Error> {
    let tile = Tile::new(z, x, y).ok_or_else(|| Error::invalid_request("no such tile"))?;
    let png = state.tiles().get(tile, query.style()?).await.map_err(|failure| {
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
    use std::fs::File;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use axum::http::{Method, StatusCode, header};
    use serde_json::json;
    use tokio::sync::{Semaphore, mpsc};
    use wiremock::matchers::{header as has_header, header_regex, method, path, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use crate::testing::{Session, TestApp, TestResponse, request};

    /// Two tiles of zoom level 7 with names on them.
    const WEST: &[u8] = include_bytes!("../../../map/tests/tiles/7-66-44.mvt");
    const EAST: &[u8] = include_bytes!("../../../map/tests/tiles/7-67-44.mvt");
    const MIB: u64 = 1024 * 1024;
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    const KIND: &str = "application/vnd.mapbox-vector-tile";

    fn vector(bytes: &[u8]) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_raw(bytes.to_vec(), KIND)
    }

    fn packed(bytes: &[u8], kind: &str) -> ResponseTemplate {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut encoder, bytes).expect("packed");
        ResponseTemplate::new(200)
            .set_body_raw(encoder.finish().expect("packed"), kind)
            .insert_header("content-encoding", "gzip")
    }

    /// Makes `upstream` say that `edition` is the current one, as often as `times`.
    async fn announce(upstream: &MockServer, edition: &str, times: u64) {
        let addresses = [format!("{}/planet/{edition}/{{z}}/{{x}}/{{y}}.pbf", upstream.uri())];
        let description = json!({ "tilejson": "3.0.0", "tiles": addresses });
        Mock::given(path("/planet"))
            .and(has_header("accept-encoding", "gzip"))
            .respond_with(packed(description.to_string().as_bytes(), "application/json"))
            .up_to_n_times(times)
            .expect(times)
            .mount(upstream)
            .await;
    }

    async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/map/tiles/{uri}")).session(session).empty()).await
    }

    fn cached(app: &TestApp, relative: &str) -> PathBuf {
        app.state().derived().map_tiles_dir().join(relative)
    }

    /// Where the tile of the light, English map is cached.
    fn picture(app: &TestApp, edition: &str, tile: &str) -> PathBuf {
        cached(app, &format!("planet/{edition}/{}-light-en-1/{tile}.png", elea_map::EDITION))
    }

    /// Puts a file into the cache that was written `age` ago.
    fn cache(app: &TestApp, relative: &str, bytes: &[u8], age: Duration) {
        let file = cached(app, relative);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("directory");
        std::fs::write(&file, bytes).expect("file");
        let file = File::options().append(true).open(&file).expect("open");
        file.set_modified(SystemTime::now().checked_sub(age).expect("after the epoch")).expect("time");
    }

    /// The width and height in the header of a PNG.
    fn size(png: &[u8]) -> (u32, u32) {
        assert_eq!(&png[1..4], b"PNG");
        let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("four bytes"));
        (number(16), number(20))
    }

    async fn asked(upstream: &MockServer) -> usize {
        upstream.received_requests().await.expect("recorded").len()
    }

    #[tokio::test]
    async fn draws_a_block_from_one_vector_tile_and_serves_the_rest_from_the_cache() {
        let upstream = MockServer::start().await;
        announce(&upstream, "a", 1).await;
        Mock::given(method("GET"))
            .and(path("/planet/a/7/66/44.pbf"))
            .and(header_regex("user-agent", r"^Elea/\d+\.\d+\.\d+ \(self-hosted photo library\)$"))
            .and(has_header("accept-encoding", "gzip"))
            .respond_with(packed(WEST, KIND))
            .expect(1)
            .mount(&upstream)
            .await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;

        let first = get(&app, &anna, "8/132/88").await;
        let again = get(&app, &anna, "8/132/88").await;
        let next = get(&app, &anna, "8/133/89").await;

        for response in [&first, &again, &next] {
            assert_eq!(response.status, StatusCode::OK);
            assert_eq!(size(&response.body), (256, 256));
            assert_eq!(response.headers[header::CONTENT_TYPE], "image/png");
            assert_eq!(response.headers[header::CACHE_CONTROL], "private, max-age=86400");
        }
        assert_eq!(first.body, again.body);
        assert_ne!(first.body, next.body);
        assert_eq!(std::fs::read(picture(&app, "a", "8/132/88")).expect("cached"), first.body);
        assert!(picture(&app, "a", "8/133/88").exists(), "drawn with the others");
    }

    #[tokio::test]
    async fn the_parameters_choose_theme_language_and_size_of_the_same_vector_tile() {
        let upstream = MockServer::start().await;
        announce(&upstream, "a", 1).await;
        Mock::given(path("/planet/a/7/66/44.pbf")).respond_with(vector(WEST)).expect(1).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;

        let plain = get(&app, &anna, "8/133/89").await.body;
        let same = get(&app, &anna, "8/133/89?theme=light&language=en&scale=1").await.body;
        let dark = get(&app, &anna, "8/133/89?theme=dark").await.body;
        let german = get(&app, &anna, "8/133/89?language=de").await.body;
        let double = get(&app, &anna, "8/133/89?theme=dark&language=de&scale=2").await.body;

        assert_eq!(plain, same);
        assert_ne!(plain, dark);
        assert_ne!(plain, german);
        assert_eq!([&plain, &dark, &german, &double].map(|png| size(png).0), [256, 256, 256, 512]);
        for query in ["theme=sepia", "theme=", "language=fr", "scale=0", "scale=3", "scale=1.5", "scale=x", "size=2"] {
            let response = get(&app, &anna, &format!("8/133/89?{query}")).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{query}"
            );
        }
    }

    #[tokio::test]
    async fn the_corners_of_the_world_exist_and_nothing_beyond_them() {
        let upstream = MockServer::start().await;
        announce(&upstream, "a", 1).await;
        // A place without data has an empty tile.
        Mock::given(path_regex("^/planet/a/")).respond_with(vector(b"")).expect(2).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        let last = (1 << 19) - 1;

        for uri in ["0/0/0".to_owned(), "1/1/1".to_owned(), format!("19/{last}/{last}")] {
            assert_eq!(get(&app, &anna, &uri).await.status, StatusCode::OK, "{uri}");
        }
        for uri in
            ["20/0/0", "0/1/0", "0/0/1", "19/524288/0", "256/0/0", "-1/0/0", "1/0/0.png", "a/b/c", "20/0/0?scale=2"]
        {
            let response = get(&app, &anna, uri).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{uri}"
            );
        }
        let requests = upstream.received_requests().await.expect("recorded");
        assert!(requests.iter().any(|request| request.url.path() == "/planet/a/14/16383/16383.pbf"));
    }

    #[tokio::test]
    async fn only_signed_in_users_and_their_apps_get_tiles() {
        let upstream = MockServer::start().await;
        announce(&upstream, "a", 1).await;
        Mock::given(path("/planet/a/0/0/0.pbf")).respond_with(vector(b"")).expect(1).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        for uri in ["/api/map/tiles/1/0/0", "/api/map/tiles/1/0/0?theme=dark&language=de&scale=2"] {
            let anonymous = app.send(request(Method::GET, uri).empty()).await;
            let visitor = app.send(request(Method::GET, uri).header("cookie", "elea_link=x").empty()).await;
            assert_eq!((anonymous.status, anonymous.error()), (StatusCode::UNAUTHORIZED, "unauthenticated".to_owned()));
            assert_eq!(visitor.status, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(asked(&upstream).await, 0);

        for uri in ["/api/map/tiles/1/0/0", "/api/map/tiles/1/0/0?theme=dark&language=de&scale=2"] {
            let device = app.send(request(Method::GET, uri).bearer(&token).empty()).await;
            assert_eq!(device.status, StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn draws_everything_anew_when_a_day_later_there_is_another_edition() {
        let upstream = MockServer::start().await;
        announce(&upstream, "new", 1).await;
        Mock::given(path("/planet/new/7/66/44.pbf")).respond_with(vector(WEST)).expect(1).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        cache(&app, "edition", b"old", DAY + Duration::from_secs(60));
        let old = picture(&app, "old", "8/132/88");
        cache(&app, old.strip_prefix(cached(&app, "")).expect("below").to_str().expect("text"), b"old", DAY);
        cache(&app, "planet/old/vector/7/66/44.mvt", EAST, DAY);

        let response = get(&app, &anna, "8/132/88").await;

        assert_eq!(size(&response.body), (256, 256));
        assert_eq!(std::fs::read_to_string(cached(&app, "edition")).expect("kept"), "new");
        assert!(!cached(&app, "planet/old").exists(), "replaced");
    }

    #[tokio::test]
    async fn keeps_to_an_edition_for_a_day_without_asking() {
        let upstream = MockServer::start().await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        cache(&app, "edition", b"old", Duration::from_secs(DAY.as_secs() - 60));
        cache(&app, "planet/old/vector/7/66/44.mvt", WEST, 9 * DAY);

        assert_eq!(get(&app, &anna, "8/132/88").await.status, StatusCode::OK);
        assert_eq!(asked(&upstream).await, 0);
    }

    #[tokio::test]
    async fn shows_what_it_has_while_the_tile_server_fails_and_asks_it_only_once() {
        let upstream = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(503)).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        cache(&app, "edition", b"old", 9 * DAY);
        cache(&app, "planet/old/vector/7/66/44.mvt", WEST, 9 * DAY);
        cache(&app, "planet/older/vector/7/67/44.mvt", EAST, 9 * DAY);
        let kept = format!("planet/older/{}-light-en-1/8/134/88.png", elea_map::EDITION);
        cache(&app, &kept, b"a picture", 9 * DAY);

        let drawn = get(&app, &anna, "8/132/88").await;
        let pictured = get(&app, &anna, "8/134/88").await;
        let drawn_from_older = get(&app, &anna, "8/134/88?theme=dark").await;

        assert_eq!(size(&drawn.body), (256, 256));
        assert_eq!(pictured.body, "a picture");
        assert_eq!(size(&drawn_from_older.body), (256, 256));
        assert_eq!(asked(&upstream).await, 1, "for the edition");
        let nothing = get(&app, &anna, "8/0/0").await;
        assert_eq!((nothing.status, nothing.error()), (StatusCode::BAD_GATEWAY, "map_unavailable".to_owned()));
    }

    #[tokio::test]
    async fn refuses_answers_that_are_no_tiles_and_keeps_none() {
        let upstream = MockServer::start().await;
        announce(&upstream, "a", 1).await;
        let answers = [
            ResponseTemplate::new(404),
            ResponseTemplate::new(302).insert_header("location", "/planet/a/7/100/0.pbf"),
            ResponseTemplate::new(200).set_body_raw("<p>", "text/html"),
            vector(&vec![0; 4 * 1024 * 1024 + 1]),
            vector(b"no tile"),
            vector(&[0x1f, 0x8b, 1, 2, 3]),
            packed(&vec![0; 16 * 1024 * 1024 + 1], KIND),
        ];
        let count = u32::try_from(answers.len()).expect("few");
        for (x, answer) in answers.into_iter().enumerate() {
            Mock::given(path(format!("/planet/a/7/{x}/0.pbf"))).respond_with(answer).expect(1).mount(&upstream).await;
        }
        Mock::given(path("/planet/a/7/100/0.pbf")).respond_with(vector(WEST)).expect(0).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), 64 * MIB);
        let anna = app.sign_up("anna", false).await;

        for x in 0..count {
            let response = get(&app, &anna, &format!("8/{}/0", 2 * x)).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_GATEWAY, "map_unavailable".to_owned()),
                "{x}"
            );
            assert!(!cached(&app, &format!("planet/a/vector/7/{x}/0.mvt")).exists(), "{x}");
        }
    }

    #[tokio::test]
    async fn an_old_picture_stays_when_the_new_vector_tile_is_broken() {
        let upstream = MockServer::start().await;
        announce(&upstream, "new", 1).await;
        Mock::given(path("/planet/new/7/66/44.pbf")).respond_with(vector(b"broken")).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        let kept = format!("planet/old/{}-light-en-1/8/132/88.png", elea_map::EDITION);
        cache(&app, &kept, b"a picture", 9 * DAY);

        assert_eq!(get(&app, &anna, "8/132/88").await.body, "a picture");
    }

    #[tokio::test]
    async fn takes_the_edition_only_from_the_tile_server_itself() {
        for address in [
            "https://elsewhere.example/planet/a/{z}/{x}/{y}.pbf",
            "SERVER/planet/../a/{z}/{x}/{y}.pbf",
            "SERVER/planet//{z}/{x}/{y}.pbf",
            "SERVER/planet/a/{z}/{x}/{y}.png",
        ] {
            let upstream = MockServer::start().await;
            let tiles = [address.replace("SERVER", &upstream.uri())];
            Mock::given(path("/planet"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "tiles": tiles })))
                .mount(&upstream)
                .await;
            let app = TestApp::with_tile_server(&upstream.uri(), MIB);
            let anna = app.sign_up("anna", false).await;

            for uri in ["1/0/0", "2/0/0"] {
                let response = get(&app, &anna, uri).await;
                assert_eq!(
                    (response.status, response.error()),
                    (StatusCode::BAD_GATEWAY, "map_unavailable".to_owned())
                );
            }
            assert_eq!(asked(&upstream).await, 1, "{address}, and not again at once");
        }
    }

    #[tokio::test]
    async fn an_answer_without_an_edition_leaves_the_known_one_and_is_not_asked_for_again_at_once() {
        let upstream = MockServer::start().await;
        Mock::given(path("/planet"))
            .respond_with(ResponseTemplate::new(200).set_body_raw("<p>", "text/html"))
            .expect(1)
            .mount(&upstream)
            .await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        cache(&app, "edition", b"old", 9 * DAY);
        cache(&app, "planet/old/vector/7/66/44.mvt", WEST, 9 * DAY);

        for uri in ["8/132/88", "8/132/88?theme=dark"] {
            assert_eq!(size(&get(&app, &anna, uri).await.body), (256, 256));
        }
    }

    #[tokio::test]
    async fn asks_the_tile_server_for_a_few_tiles_at_a_time_and_for_each_once() {
        let answers = Arc::new(Semaphore::new(0));
        let (ask, mut asked) = mpsc::unbounded_channel();
        let upstream = axum::Router::new().fallback({
            let answers = Arc::clone(&answers);
            async move || {
                ask.send(()).expect("the test listens");
                answers.acquire().await.expect("open").forget();
                ([(header::CONTENT_TYPE, KIND)], "")
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = format!("http://{}", listener.local_addr().expect("address"));
        tokio::spawn(axum::serve(listener, upstream).into_future());
        let app = Arc::new(TestApp::with_tile_server(&address, MIB));
        let anna = app.sign_up("anna", false).await;
        cache(&app, "edition", b"a", Duration::ZERO);

        // Two tiles of each of ten blocks.
        let requests: Vec<_> = (0..20)
            .map(|x| {
                let (app, anna) = (Arc::clone(&app), anna.clone());
                tokio::spawn(async move { get(&app, &anna, &format!("5/{x}/0")).await.status })
            })
            .collect();
        for _ in 0..4 {
            asked.recv().await.expect("asked for");
        }
        assert!(tokio::time::timeout(Duration::from_millis(300), asked.recv()).await.is_err(), "a fifth has to wait");

        answers.add_permits(20);
        for request in requests {
            assert_eq!(request.await.expect("served"), StatusCode::OK);
        }
        assert_eq!(asked.len(), 6, "the rest, each once");
    }

    #[tokio::test]
    async fn keeps_the_cache_within_its_size_forgetting_the_least_recently_used_first() {
        let upstream = MockServer::start().await;
        announce(&upstream, "a", 1).await;
        Mock::given(path_regex("^/planet/a/")).respond_with(vector(b"")).mount(&upstream).await;
        let app = TestApp::with_tile_server(&upstream.uri(), MIB);
        let anna = app.sign_up("anna", false).await;
        let block = get(&app, &anna, "4/0/0").await.body.len() * 4;

        let app = TestApp::with_tile_server(&upstream.uri(), u64::try_from(block * 3).expect("small"));
        let anna = app.sign_up("anna", false).await;
        cache(&app, "edition", b"a", Duration::ZERO);
        for x in [0, 2, 4] {
            get(&app, &anna, &format!("4/{x}/0")).await;
        }
        // Used again, so the first block is no longer the least recently used, but for its other tiles.
        for tile in ["4/0/0", "4/1/0", "4/0/1", "4/1/1"] {
            get(&app, &anna, tile).await;
        }
        get(&app, &anna, "4/6/0").await;

        let kept: Vec<bool> = (0..4).map(|x| picture(&app, "a", &format!("4/{}/0", 2 * x)).exists()).collect();
        assert_eq!(kept, [true, false, false, true]);
        assert_eq!(get(&app, &anna, "4/2/0").await.status, StatusCode::OK, "drawn again");
    }
}
