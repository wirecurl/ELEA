//! What the files tell that come to somebody through an album, by a link or as a member, whatever they ask for. The
//! routes come from the OpenAPI document, so a new one fails here until somebody decided what it may tell.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use elea_protocol::ResourceRole;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_links::tests::{album, link};
use crate::api::album_members::privacy_tests::document;
use crate::api::album_members::tests::share;
use crate::api::commands::edit_tests::{applied, set, turned};
use crate::api::commands::trim_tests::trim;
use crate::api::copies::secrecy_tests::{H264, PHOTO_TAGS, VIDEO_TAGS, film, library, look, secrets};
use crate::api::copies::tests::{Running, run_jobs};
use crate::storage::Sha256;
use crate::testing::{Session, TestApp, TestResponse, request};

const LINK: &str = "/api/public/links/{token}";
const ALBUM: &str = "/api/albums/{id}";
/// The assets that move.
const MOVING: [&str; 6] =
    ["motion photo", "light video", "heavy video", "trimmed video", "video with other sound", "Live Photo"];
/// Those whose files are made anew, so that they tell nothing even where the original may be had.
const MADE: [&str; 2] = ["edited", "trimmed video"];

/// An album of Anna's with one asset of every kind, each of which tells of the place. Ben is a member, and there is a
/// link to it.
struct Album {
    app: TestApp,
    ben: Session,
    id: Uuid,
    token: String,
    assets: Vec<(&'static str, Uuid)>,
    /// What the video made of the trimmed one is called.
    trim: String,
    _running: Running,
}

impl Album {
    async fn new(allow_downloads: bool) -> Self {
        let app = TestApp::new();
        let running = run_jobs(&app);
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        let mut assets = library(&app, &anna.id).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        // Only its sound is made anew for the light version, which keeps the picture with what the camera wrote in it.
        let other_sound = film(dir.path(), "a.mov", &[&H264[..], &["-c:a", "pcm_s16le"]].concat());
        let other_sound = app.ingest(&anna.id, &other_sound, ResourceRole::Video, "a.mov").await;
        assets.push(("video with other sound", other_sound));
        let (_, device) = app.device("anna").await;
        let live = app.live_photo_with(&device, &film(dir.path(), "live.mov", &H264)).await;
        assets.push(("Live Photo", live));
        let asset = |wanted| assets.iter().find(|(kind, _)| *kind == wanted).expect("there").1;
        for (quarters, version) in [(2, "Secret draft"), (1, "Secret print")] {
            let mut edit = set(asset("edited"), &turned(quarters));
            edit["keep"] = json!({ "name": version });
            applied(&app, &anna, &edit).await;
        }
        applied(&app, &anna, &trim(asset("trimmed video"), (1000, 3000))).await;
        let id = album(&app, &anna, &assets.iter().map(|&(_, asset)| asset).collect::<Vec<_>>()).await;
        share(&app, &anna, id, &ben, "viewer").await;
        app.sql("UPDATE albums SET allow_downloads = ?1", [allow_downloads]).await;
        let (_, token) = link(&app, &anna, id, &json!({ "allowDownloads": allow_downloads })).await;
        while app.query_i64("SELECT count(*) FROM trims WHERE state = 'ready'", []).await == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let trim = app.query_text("SELECT rendering_id FROM trims").await;
        Self { app, ben, id, token, assets, trim, _running: running }
    }

    fn uri(&self, route: &str, asset: Uuid) -> String {
        let route = route.strip_prefix(LINK).map_or_else(
            || route.replace(ALBUM, &format!("/api/albums/{}", self.id)),
            |rest| format!("/api/public/links/{}{rest}", self.token),
        );
        route.replace("{assetId}", &asset.to_string()).replace("{id}", &asset.to_string())
    }

    /// What Ben gets as a member and somebody without an account by the link.
    async fn ask(&self, uri: &str, range: Option<&str>) -> TestResponse {
        let mut asked = request(Method::GET, uri);
        if uri.starts_with("/api/albums/") {
            asked = asked.session(&self.ben);
        }
        if let Some(range) = range {
            asked = asked.header(header::RANGE, range);
        }
        let response = self.app.send(asked.empty()).await;
        for (name, value) in &response.headers {
            assert_eq!(secrets(value.as_bytes()), [""; 0], "{uri}: {name}");
            assert!(!names_a_version(value.as_bytes()), "{uri}: {name}");
        }
        if uri.starts_with("/api/public/") {
            assert_eq!(response.headers.get(header::LAST_MODIFIED), None, "{uri} tells when it came into the library");
        }
        assert_eq!(response.headers.get("elea-has-light-version"), None, "{uri}: there is no better one to be had");
        response
    }

    /// The answer once nothing is left to make for it.
    async fn wait(&self, uri: &str) -> TestResponse {
        for _ in 0..3000 {
            let response = self.ask(uri, None).await;
            let is_coming = response.status == StatusCode::ACCEPTED && response.body.is_empty()
                || response.status == StatusCode::NOT_FOUND && response.error() == "not_ready";
            if !is_coming {
                return response;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{uri} never comes");
    }

    /// Everything a client can ask for of a video.
    fn wishes(&self) -> Vec<String> {
        let guessed = Uuid::now_v7();
        let extents = [
            String::new(),
            "&whole=true".to_owned(),
            format!("&trim={}", self.trim),
            format!("&trim={guessed}"),
            "&v=1".to_owned(),
        ];
        ["", "h264,aac", "h264,hevc,vp9,av1,aac,mp3,opus"]
            .iter()
            .flat_map(|codecs| ["", "&quality=light"].map(|quality| format!("?codecs={codecs}{quality}")))
            .flat_map(|wish| extents.iter().map(move |extent| format!("{wish}{extent}")).collect::<Vec<_>>())
            .collect()
    }
}

/// What a route gives through an album.
enum Gives {
    Picture,
    Video,
    /// The original, for those who may download it.
    Download,
    /// JSON about the album and its assets, or that they may not know.
    Words,
}

fn route(path: &str) -> Gives {
    let below = path.strip_prefix(LINK).or_else(|| path.strip_prefix(ALBUM)).expect("a route of an album");
    match below {
        "/assets/{id}/thumbnail"
        | "/assets/{assetId}/thumbnail"
        | "/assets/{id}/preview"
        | "/assets/{assetId}/preview" => Gives::Picture,
        "/assets/{id}/video" | "/assets/{assetId}/video" => Gives::Video,
        "/assets/{id}/original" | "/assets/{assetId}/original" => Gives::Download,
        "" | "/assets" | "/criteria" | "/links" | "/sharing" => Gives::Words,
        _ => panic!("decide what {path} may tell somebody who sees the album"),
    }
}

/// The routes by which files or words about an album come to a guest or a member.
fn routes() -> Vec<String> {
    let document = document();
    let paths = document["paths"].as_object().expect("paths");
    let read = paths.iter().filter(|(_, item)| item.get("get").is_some()).map(|(path, _)| path.clone());
    let routes: Vec<_> = read.filter(|path| path.starts_with("/api/public/") || path.starts_with(ALBUM)).collect();
    for route in [LINK, ALBUM].map(|root| routes.iter().filter(|path| path.starts_with(root)).count()) {
        assert!(route >= 5, "{routes:?}");
    }
    routes
}

/// What ffmpeg says of itself in a video that it encoded.
fn is_of_ffmpeg(name: &str, value: &Value) -> bool {
    let says = |word: &str| value.as_str().is_some_and(|value| value.starts_with(word));
    match name {
        "ItemList:Encoder" => says("Lavf"),
        "Track1:CompressorName" => says("Lavc"),
        "QuickTime:HandlerVendorID" => value == "appl",
        _ => false,
    }
}

/// Whether `bytes` tell what somebody kept the edited photo as.
fn names_a_version(bytes: &[u8]) -> bool {
    ["Secret draft", "Secret print"].iter().any(|name| contains(bytes, name))
}

fn contains(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|part| part == text.as_bytes())
}

/// Looks into every file once, however often it comes.
#[derive(Default)]
struct Reader {
    known: HashSet<Sha256>,
}

impl Reader {
    /// Fails when the file tells anything beside the picture and the sound.
    fn read(&mut self, what: &str, file: &TestResponse) {
        if !self.known.insert(Sha256::of(&file.body)) {
            return;
        }
        assert!(!names_a_version(&file.body), "{what}");
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("file");
        std::fs::write(&path, &file.body).expect("written");
        let found = look(&path);
        assert_eq!(found.secrets, [""; 0], "{what}");
        let is_video = file.headers[header::CONTENT_TYPE] == "video/mp4";
        let mut beside = found.beside(if is_video { VIDEO_TAGS } else { PHOTO_TAGS });
        beside.retain(|name, value| !is_of_ffmpeg(name, value));
        assert_eq!(beside, BTreeMap::new(), "{what}");
        let told = Value::Object(found.tags).to_string();
        assert!(!told.contains("Secret"), "{what}: {told}");
        if !what.contains("/original") {
            // Not just the year, which may be part of a size.
            assert!(!["2024:", "2024-"].iter().any(|date| told.contains(date)), "{what} tells when: {told}");
        }
    }
}

#[tokio::test]
async fn whoever_sees_an_album_gets_the_picture_and_the_sound_and_nothing_else() {
    let album = Album::new(false).await;
    let mut reader = Reader::default();
    for path in routes() {
        let gives = route(&path);
        if matches!(gives, Gives::Words) {
            let words = album.ask(&album.uri(&path, Uuid::nil()), None).await;
            assert_eq!(secrets(&words.body), [""; 0], "{path}");
            assert!(!names_a_version(&words.body) && !contains(&words.body, "\"versions\""), "{path}");
            continue;
        }
        for &(kind, asset) in &album.assets {
            let uri = album.uri(&path, asset);
            match gives {
                Gives::Picture => {
                    let picture = album.wait(&uri).await;
                    assert_eq!(picture.status, StatusCode::OK, "{kind}: {uri}: {:?}", picture.body);
                    reader.read(&format!("{kind}: {uri}"), &picture);
                }
                Gives::Download => {
                    let refused = album.ask(&uri, None).await;
                    let expected = (StatusCode::FORBIDDEN, "downloads_not_allowed".to_owned());
                    assert_eq!((refused.status, refused.error()), expected, "{kind}: {uri}");
                }
                Gives::Video => plays_bare(&album, &mut reader, kind, &uri).await,
                Gives::Words => {}
            }
        }
    }
}

/// Fails when anything that can be asked for of the video at `uri` tells more than it shows, or when nothing plays.
async fn plays_bare(album: &Album, reader: &mut Reader, kind: &str, uri: &str) {
    for wish in album.wishes() {
        let what = format!("{kind}: {uri}{wish}");
        let video = album.wait(&format!("{uri}{wish}")).await;
        let is_there =
            MOVING.contains(&kind) && !wish.contains("&trim=") && !(kind == "trimmed video" && wish.contains("whole"))
                || kind == "trimmed video" && wish.contains(&album.trim);
        if !is_there {
            assert_eq!((video.status, &*video.error()), (StatusCode::NOT_FOUND, "video_not_found"), "{what}");
            continue;
        }
        assert_eq!(video.status, StatusCode::OK, "{what}: {:?}", video.body);
        assert_eq!(video.headers[header::CONTENT_TYPE], "video/mp4", "{what}");
        reader.read(&what, &video);
        let part = album.ask(&format!("{uri}{wish}"), Some("bytes=100-299")).await;
        assert_eq!(part.status, StatusCode::PARTIAL_CONTENT, "{what}");
        assert_eq!(part.body, video.body[100..300], "{what}: a range of the same file");
        assert_eq!(part.headers[header::ETAG], video.headers[header::ETAG], "{what}");
    }
}

/// Fails when the download at `uri` tells more than when the photo was taken and by whom.
async fn saves_bare(album: &Album, reader: &mut Reader, kind: &str, uri: &str) {
    let what = format!("{kind}: {uri}");
    let file = album.wait(uri).await;
    assert_eq!(file.status, StatusCode::OK, "{what}: {:?}", file.body);
    let is_video = kind.contains("video");
    let (media_type, extension) = if is_video { ("video/mp4", "mp4") } else { ("image/jpeg", "jpg") };
    assert_eq!(file.headers[header::CONTENT_TYPE], media_type, "{what}");
    let name = file.headers[header::CONTENT_DISPOSITION].to_str().expect("text");
    // The photo of the Live Photo does not tell when it was taken.
    let known = if kind == "Live Photo" { "photo" } else { "2024-" };
    assert!(
        name.starts_with(&format!("attachment; filename=\"{known}")) && name.ends_with(&format!(".{extension}\"")),
        "{name}"
    );
    reader.read(&what, &file);
    let part = album.ask(uri, Some("bytes=100-299")).await;
    assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &file.body[100..300]), "{what}");
    assert_eq!(part.headers[header::ETAG], file.headers[header::ETAG], "{what}");
}

#[tokio::test]
async fn where_downloads_are_allowed_a_guest_still_gets_nothing_but_the_picture_and_the_sound() {
    let album = Album::new(true).await;
    let mut reader = Reader::default();
    for path in routes() {
        for &(kind, asset) in &album.assets {
            let uri = album.uri(&path, asset);
            match route(&path) {
                Gives::Video if path.starts_with(LINK) => plays_bare(&album, &mut reader, kind, &uri).await,
                Gives::Download if path.starts_with(LINK) => saves_bare(&album, &mut reader, kind, &uri).await,
                Gives::Download if MADE.contains(&kind) => {
                    let file = album.wait(&uri).await;
                    assert_eq!(file.status, StatusCode::OK, "{kind}: {uri}: {:?}", file.body);
                    reader.read(&format!("{kind}: {uri}"), &file);
                }
                Gives::Picture | Gives::Video | Gives::Download | Gives::Words => {}
            }
        }
    }
}
