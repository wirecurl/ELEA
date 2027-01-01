mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{MemorySecrets, open, paths, wait_for, wait_for_queue};
use elea_library::{Event, ExportControl, ImageSize, Library, Scope};
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const ASSET: &str = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d";
const USER: &str = "5e2f3a4b-1c7d-4b82-8d66-0b6c9a3e8f2d";

fn jpeg() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgb8(300, 200)
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
        .expect("encode");
    bytes
}

async fn server() -> MockServer {
    let server = server_without_user().await;
    Mock::given(path("/api/users/me"))
        .and(header("x-api-key", "the-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": USER, "name": "Ada", "email": "ada@example.com"
        })))
        .mount(&server)
        .await;
    server
}

/// A library of one asset; who the user is, the test decides. The server is not lent to another test afterwards, as those
/// of `MockServer::start` are: a library still syncs after its test.
async fn server_without_user() -> MockServer {
    let server = MockServer::builder().start().await;
    let ok = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(path("/api/server/version"))
        .respond_with(ok(json!({ "major": 3, "minor": 4, "patch": 2 })))
        .mount(&server)
        .await;
    Mock::given(path("/api/server/features")).respond_with(ok(json!({ "trash": true }))).mount(&server).await;
    Mock::given(path("/api/timeline/buckets"))
        .and(query_param("visibility", "timeline"))
        .respond_with(ok(json!([{ "timeBucket": "2026-11-01", "count": 1 }])))
        .mount(&server)
        .await;
    Mock::given(path("/api/timeline/buckets")).respond_with(ok(json!([]))).mount(&server).await;
    Mock::given(path("/api/timeline/bucket"))
        .and(query_param("timeBucket", "2026-11-01"))
        .respond_with(ok(json!({
            "id": [ASSET], "ownerId": [USER], "fileCreatedAt": ["2026-11-25T23:30:00"],
            "localOffsetHours": [1], "createdAt": ["2026-11-26T08:00:00"], "ratio": [1.5],
            "thumbhash": [null], "isImage": [true], "duration": [null], "isFavorite": [false],
            "isTrashed": [false], "visibility": ["timeline"], "livePhotoVideoId": [null],
            "city": ["Esslingen"], "country": ["Germany"], "latitude": [48.7], "longitude": [9.3]
        })))
        .mount(&server)
        .await;
    Mock::given(path("/api/albums")).respond_with(ok(json!([]))).mount(&server).await;
    Mock::given(path("/api/people"))
        .respond_with(ok(json!({ "people": [], "hasNextPage": false, "hidden": 0, "total": 0 })))
        .mount(&server)
        .await;
    Mock::given(path("/api/memories")).respond_with(ok(json!([]))).mount(&server).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/assets/{ASSET}")))
        .respond_with(ok(json!({
            "id": ASSET, "originalFileName": "IMG_0001.HEIC", "originalMimeType": "image/heic",
            "width": 4032, "height": 3024,
            "exifInfo": { "make": "Apple", "model": "iPhone 15 Pro", "fNumber": 1.8, "iso": 80 },
            "people": [{ "id": USER, "name": "Ada", "isHidden": false }]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/assets/{ASSET}/thumbnail")))
        .and(query_param("size", "preview"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(jpeg()))
        // Fetched at most once; after that the cache answers.
        .expect(..=1)
        .mount(&server)
        .await;
    server
}

#[test]
fn signs_in_reads_the_library_and_caches_images() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    assert!(library.account().is_none());

    let account = library.sign_in(&server.uri(), "the-key", true).expect("sign in");
    assert_eq!(account.user_name, "Ada");
    assert!(account.read_only);
    assert_eq!(secrets.0.lock().expect("lock").values().next().map(String::as_str), Some("the-key"));

    let finished = wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    assert_eq!(finished, Event::RefreshFinished);
    let rows = library.timeline(&Scope::Library).expect("timeline");
    assert_eq!(rows.len(), 1);
    assert_eq!(library.asset_id(rows[0].key).expect("id"), ASSET);
    assert_eq!(library.place(rows[0].key).expect("place").map(|names| names.city).as_deref(), Some("Esslingen"));

    let details = library.details(rows[0].key).expect("details").asset;
    assert_eq!(details.file_name, "IMG_0001.HEIC");
    assert_eq!(details.camera_model.as_deref(), Some("iPhone 15 Pro"));
    assert_eq!(details.people.len(), 1);

    let full = library.image(rows[0].key, ImageSize::Full).expect("image").image;
    assert_eq!((full.width, full.height), (300, 200));
    let large = library.image(rows[0].key, ImageSize::Large).expect("cached image").image;
    assert_eq!((large.width, large.height), (300, 200));
    drop(library);

    let (reopened, _events) = open(&paths(&directory), &secrets);
    assert_eq!(reopened.account().map(|account| account.login), Some("ada@example.com".to_owned()));
    assert_eq!(reopened.timeline(&Scope::Library).expect("timeline").len(), 1);

    reopened.sign_out().expect("sign out");
    assert!(matches!(reopened.details(rows[0].key), Err(elea_library::Error::UnknownAsset)));
    assert!(reopened.account().is_none());
    assert_eq!(reopened.timeline(&Scope::Library).expect("timeline").len(), 0);
    assert_eq!(secrets.0.lock().expect("lock").len(), 0);
    runtime.block_on(server.verify());
}

#[test]
fn a_kept_image_asks_nothing_of_the_server() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        let mut small = Vec::new();
        image::DynamicImage::new_rgb8(30, 20)
            .write_to(&mut std::io::Cursor::new(&mut small), image::ImageFormat::Jpeg)
            .expect("encode");
        Mock::given(method("GET"))
            .and(path(format!("/api/assets/{ASSET}/thumbnail")))
            .and(query_param("size", "thumbnail"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(small))
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in(&server.uri(), "the-key", true).expect("sign in");
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    let requests = || runtime.block_on(server.received_requests()).expect("recorded").len();
    let kept = || {
        let before = requests();
        let kept = library.kept_image(key, ImageSize::Full).map(|kept| (kept.image.width, kept.image.height));
        assert_eq!(requests(), before, "it asked the server");
        kept
    };

    assert!(matches!(kept(), Err(elea_library::Error::NotKept)));
    library.image(key, ImageSize::Regular).expect("the small one");
    assert_eq!(kept().expect("the small one is kept"), (30, 20));
    library.image(key, ImageSize::Full).expect("the large one");
    assert_eq!(kept().expect("both are kept"), (300, 200));
    assert!(matches!(library.kept_image(key + 1, ImageSize::Full), Err(elea_library::Error::UnknownAsset)));
}

#[test]
fn a_rejected_key_leaves_the_library_signed_out() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = MockServer::builder().start().await;
        Mock::given(path("/api/server/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "major": 3, "minor": 4, "patch": 2 })))
            .mount(&server)
            .await;
        Mock::given(path("/api/server/features"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "trash": true })))
            .mount(&server)
            .await;
        Mock::given(path("/api/users/me")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, _events) = open(&paths(&directory), &secrets);

    let error = library.sign_in(&server.uri(), "wrong-key", false).expect_err("rejected");
    assert!(matches!(error, elea_library::Error::Server(elea_immich::Error::Unauthorized)), "{error:?}");
    assert!(library.account().is_none());
    assert_eq!(secrets.0.lock().expect("lock").len(), 0);
}

#[test]
fn streams_videos_with_the_key_and_byte_ranges() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        Mock::given(method("GET"))
            .and(path(format!("/api/assets/{ASSET}/video/playback")))
            .and(header("x-api-key", "the-key"))
            .and(header("range", "bytes=2-5"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-type", "video/mp4")
                    .insert_header("content-range", "bytes 2-5/10")
                    .insert_header("accept-ranges", "bytes")
                    .insert_header("x-powered-by", "Immich")
                    .set_body_bytes(b"2345".to_vec()),
            )
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in(&server.uri(), "the-key", true).expect("sign in");
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    assert_eq!(library.live_video_url(key).expect("not a live photo"), None);
    let url = library.video_url(key, false, elea_library::VideoExtent::default()).expect("url");
    assert!(url.starts_with("http://127.0.0.1:"));
    assert!(!url.contains("the-key"));
    assert_ne!(
        library.video_url(key, false, elea_library::VideoExtent::default()).expect("a url for another player"),
        url
    );

    let http = reqwest::Client::new();
    runtime.block_on(async {
        let response = http.get(&url).header("range", "bytes=2-5").send().await.expect("response");
        assert_eq!(response.status(), 206);
        assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
        assert_eq!(response.headers()["content-type"], "video/mp4");
        assert!(response.headers().get("x-powered-by").is_none());
        assert_eq!(response.bytes().await.expect("body").as_ref(), b"2345");

        let (base, video) = url.split_once("/videos/").expect("a video");
        let (origin, _) = base.rsplit_once('/').expect("token in url");
        let guessed = http.get(format!("{origin}/0000/videos/{video}")).send().await.expect("response");
        assert_eq!(guessed.status(), 404);
        let posted = http.post(&url).send().await.expect("response");
        assert_eq!(posted.status(), 405);
        // Immich serves no tiles, so the map gets none here either.
        let tile = http.get(format!("{base}/tiles/dark-en-1/0/0/0.png")).send().await.expect("response");
        assert_eq!(tile.status(), 502);
    });
    for (language, is_double) in [("en", false), ("de", true)] {
        let url = library.map_tiles_url(language, is_double).expect("tiles");
        assert_eq!(url, "https://tile.openstreetmap.org/");
    }

    library.sign_out().expect("sign out");
    let signed_out = runtime.block_on(http.get(&url).send()).expect("response");
    assert_eq!(signed_out.status(), 503);
}

#[test]
fn searches_with_a_read_only_key_and_keeps_the_results() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        Mock::given(method("POST"))
            .and(path("/api/search/smart"))
            .and(header("x-api-key", "the-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "albums": { "items": [], "count": 0, "total": 0 },
                "assets": { "items": [{ "id": "2d8e1c5a-0b4f-4c93-9e77-3a4b5c6d7e8f" }, { "id": ASSET }], "count": 2, "total": 2 }
            })))
            .expect(1)
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    let scope = Scope::Search("snow".to_owned());
    assert!(matches!(library.search("snow", "en", 10), Err(elea_library::Error::SignedOut)));

    library.sign_in(&server.uri(), "the-key", true).expect("sign in");
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    assert_eq!(library.timeline(&scope).expect("before").len(), 0);
    let found = library.search("snow", "en", 10).expect("search");
    let told = elea_library::Found { total: 2, ..Default::default() };
    assert_eq!(found, told, "Immich tells of no texts, and searches what photos show");
    let rows = library.timeline(&scope).expect("results");
    assert_eq!(rows.len(), 1, "assets the library does not hold are left out");
    assert_eq!(library.asset_id(rows[0].key).expect("id"), ASSET);
    runtime.block_on(server.verify());
}

#[test]
fn exports_originals_without_replacing_files() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        Mock::given(method("GET"))
            .and(path(format!("/api/assets/{ASSET}/original")))
            .and(header("x-api-key", "the-key"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"original bytes".to_vec()))
            .expect(2)
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let target = tempfile::tempdir().expect("target");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in(&server.uri(), "the-key", true).expect("sign in");
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    let first = library.export_original(key, target.path(), &ExportControl::default()).expect("export");
    let second = library.export_original(key, target.path(), &ExportControl::default()).expect("export again");
    assert_eq!(first, target.path().join("IMG_0001.HEIC"));
    assert_eq!(second, target.path().join("IMG_0001 (2).HEIC"));
    assert_eq!(std::fs::read(&first).expect("read"), b"original bytes");

    let missing = target.path().join("missing");
    assert!(library.export_original(key, &missing, &ExportControl::default()).is_err());
    assert!(matches!(
        library.export_original(-1, target.path(), &ExportControl::default()),
        Err(elea_library::Error::UnknownAsset)
    ));

    runtime.block_on(
        Mock::given(path(format!("/api/assets/{ASSET}/original")))
            .respond_with(ResponseTemplate::new(500))
            .with_priority(1)
            .mount(&server),
    );
    assert!(library.export_original(key, target.path(), &ExportControl::default()).is_err());
    assert_eq!(std::fs::read_dir(target.path()).expect("list").count(), 2, "a failed export leaves no file");
    runtime.block_on(server.verify());
}

#[test]
fn keeps_the_account_in_step_with_the_user_on_the_server() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server_without_user().await;
        let user = |name: &str, picture: Option<&str>| {
            ResponseTemplate::new(200).set_body_json(json!({
                "id": USER, "name": name, "email": "ada@example.com", "avatarColor": "purple",
                "profileImagePath": picture.map_or("", |_| "/data/profile/ada.webp"),
                "profileChangedAt": picture.unwrap_or("2026-01-01T00:00:00Z")
            }))
        };
        Mock::given(path("/api/users/me"))
            .respond_with(user("Ada", Some("first")))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(path("/api/users/me"))
            .respond_with(user("Ada Lovelace", Some("second")))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(path("/api/users/me")).respond_with(user("Ada Lovelace", None)).mount(&server).await;
        Mock::given(path(format!("/api/users/{USER}/profile-image")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(jpeg()))
            .expect(1)
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);

    let account = library.sign_in(&server.uri(), "the-key", true).expect("sign in");
    assert_eq!((account.avatar_color.as_str(), account.picture.as_deref()), ("purple", Some("first")));
    wait_for(&events, |event| *event == Event::AccountChanged);
    assert_eq!(
        wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..))),
        Event::RefreshFinished
    );
    let account = library.account().expect("account");
    assert_eq!((account.user_name.as_str(), account.picture.as_deref()), ("Ada Lovelace", Some("second")));

    let picture = library.picture().expect("picture");
    assert_eq!((picture.width, picture.height), (300, 200));
    library.picture().expect("cached picture");

    library.refresh();
    assert_eq!(
        wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..))),
        Event::RefreshFinished
    );
    assert_eq!(library.account().expect("account").picture, None);
    assert!(matches!(library.picture(), Err(elea_library::Error::NoPicture)));
    drop(library);

    let (reopened, _events) = open(&paths(&directory), &secrets);
    let account = reopened.account().expect("account");
    assert_eq!((account.user_name.as_str(), account.avatar_color.as_str()), ("Ada Lovelace", "purple"));
    runtime.block_on(server.verify());
}

#[test]
fn learns_when_the_server_stops_keeping_a_trash() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    assert!(library.sign_in(&server.uri(), "the-key", false).expect("sign in").keeps_trash);
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));

    runtime.block_on(
        Mock::given(path("/api/server/features"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "trash": false })))
            .with_priority(1)
            .mount(&server),
    );
    library.refresh();
    wait_for(&events, |event| *event == Event::AccountChanged);
    assert!(!library.account().expect("account").keeps_trash);
    drop(library);

    let (reopened, _events) = open(&paths(&directory), &secrets);
    assert!(!reopened.account().expect("account").keeps_trash);
}

fn signed_in(server: &MockServer, directory: &tempfile::TempDir, read_only: bool) -> (Library, Receiver<Event>) {
    let (library, events) = open(&paths(directory), &MemorySecrets::default());
    library.sign_in(&server.uri(), "the-key", read_only).expect("sign in");
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    (library, events)
}

#[test]
fn the_picture_of_a_photo_that_went_goes_with_it() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let answer =
        |address: String, answer: ResponseTemplate| Mock::given(path(address)).respond_with(answer).with_priority(1);
    let server = runtime.block_on(async {
        let server = server().await;
        let ada = json!({ "id": USER, "name": "Ada", "isHidden": false, "isFavorite": false, "birthDate": null });
        let people = json!({ "people": [ada], "hasNextPage": false, "hidden": 0, "total": 1 });
        answer("/api/people".to_owned(), ResponseTemplate::new(200).set_body_json(people)).mount(&server).await;
        for address in [format!("/api/people/{USER}/thumbnail"), format!("/api/assets/{ASSET}/thumbnail")] {
            answer(address, ResponseTemplate::new(200).set_body_bytes(jpeg())).mount(&server).await;
        }
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, true);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    library.image(key, ImageSize::Regular).expect("a picture");
    library.face(USER).expect("a face");
    assert_eq!(kept(&directory).len(), 2);

    let none = ResponseTemplate::new(200).set_body_json(json!([]));
    runtime.block_on(answer("/api/timeline/buckets".to_owned(), none).mount(&server));
    library.refresh();
    wait_for(&events, |event| *event == Event::RefreshFinished);

    assert_eq!(library.timeline(&Scope::Library).expect("timeline").len(), 0);
    let kept = kept(&directory);
    assert!(kept.len() == 1 && kept[0].ends_with(USER), "only the face of a person who is still there: {kept:?}");
}

/// Has the server hold `answer` back until the sender is dropped; the receiver tells when it was asked for.
fn held_back(
    answer: ResponseTemplate,
) -> (impl Fn(&Request) -> ResponseTemplate + Send + Sync, Receiver<()>, Sender<()>) {
    let (ask, asked) = channel();
    let (go, gone) = channel::<()>();
    let gone = Mutex::new(gone);
    let answer = move |_: &Request| {
        let _ = ask.send(());
        let _ = gone.lock().expect("lock").recv();
        answer.clone()
    };
    (answer, asked, go)
}

fn favorite_request() -> wiremock::MockBuilder {
    Mock::given(method("PUT"))
        .and(path("/api/assets"))
        .and(header("x-api-key", "the-key"))
        .and(body_json(json!({ "ids": [ASSET], "isFavorite": true })))
}

#[test]
fn changes_show_at_once_and_reach_the_server() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    // The server answers only once the test has looked, or it could take the change back first.
    let (look, looked) = channel();
    let looked = Mutex::new(looked);
    let server = runtime.block_on(async {
        let server = server().await;
        let answer = move |_: &Request| {
            let _ = looked.lock().expect("lock").recv();
            ResponseTemplate::new(204)
        };
        favorite_request().respond_with(answer).expect(1).mount(&server).await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    library.set_favorite(&[key], true).expect("favorite");
    assert_eq!(library.timeline(&Scope::Favorites).expect("favorites").len(), 1);
    look.send(()).expect("the server waits");
    library.set_favorite(&[], true).expect("nothing to do");
    wait_for_queue(&library, &events, |queue| queue.pending == 0);
    // Once the queue is empty a refresh confirms the change; this server never takes it in.
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(library.timeline(&Scope::Favorites).expect("favorites").len(), 0);
    assert_eq!(library.queue().expect("queue"), elea_library::Queue::default());
    runtime.block_on(server.verify());
}

#[test]
fn a_change_the_server_rejects_is_undone_and_reported() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        favorite_request()
            .respond_with(
                ResponseTemplate::new(400).set_body_json(json!({ "message": "Not found or no asset.update access" })),
            )
            .expect(1)
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    library.set_favorite(&[key], true).expect("favorite");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    let Event::ChangeFailed(kind, message) = failed else { unreachable!() };
    assert_eq!(kind, elea_library::ErrorKind::Other);
    assert!(message.contains("no asset.update access"), "{message}");
    assert_eq!(library.timeline(&Scope::Favorites).expect("favorites").len(), 0);
    assert_eq!(library.queue().expect("queue").pending, 0);
    runtime.block_on(server.verify());
}

/// Takes no change until told that it is back, and tells of each one it is asked to take.
struct Away {
    asked: Receiver<()>,
    back: Arc<AtomicBool>,
}

impl Away {
    fn mount(runtime: &tokio::runtime::Runtime, server: &MockServer) -> Self {
        let (ask, asked) = channel();
        let back = Arc::new(AtomicBool::new(false));
        let answers = Arc::clone(&back);
        let answer = move |_: &Request| {
            let _ = ask.send(());
            ResponseTemplate::new(if answers.load(Ordering::SeqCst) { 204 } else { 503 })
        };
        runtime.block_on(Mock::given(method("PUT")).and(path("/api/assets")).respond_with(answer).mount(server));
        Self { asked, back }
    }

    fn wait_until_asked(&self) {
        self.asked.recv_timeout(Duration::from_secs(10)).expect("asked in time");
    }

    /// Queues changes, each of which is a reason to try again at once, until the next try would be half a minute away.
    fn exhaust(&self, library: &Library, key: i64) {
        for attempt in 0..5 {
            library.set_description(key, &attempt.to_string()).expect("describe");
            self.wait_until_asked();
        }
    }
}

#[test]
fn changes_wait_while_the_server_is_away_and_go_once_it_answers() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let away = Away::mount(&runtime, &server);
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    library.set_favorite(&[key], true).expect("favorite");
    wait_for_queue(&library, &events, |queue| queue.held_up.is_some());
    let queue = library.queue().expect("queue");
    assert_eq!(queue.pending, 1);
    assert_eq!(queue.held_up.map(|(kind, _)| kind), Some(elea_library::ErrorKind::Offline));
    assert_eq!(library.timeline(&Scope::Favorites).expect("still shown").len(), 1);

    // A refresh that gets through tells the queue to try again at once.
    away.exhaust(&library, key);
    away.back.store(true, Ordering::SeqCst);
    library.refresh();
    wait_for_queue(&library, &events, |queue| *queue == elea_library::Queue::default());
}

#[test]
fn signing_out_leaves_nothing_held_up_by_a_change_on_its_way() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let away = Away::mount(&runtime, &server);
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    away.exhaust(&library, key);
    let (answer, asked, go) = held_back(ResponseTemplate::new(503));
    runtime.block_on(
        Mock::given(method("PUT")).and(path("/api/assets")).respond_with(answer).with_priority(1).mount(&server),
    );
    library.set_description(key, "Snow").expect("describe");
    asked.recv_timeout(Duration::from_secs(10)).expect("on its way");

    library.sign_out().expect("sign out");
    events.try_iter().for_each(drop);
    drop(go);

    let told = events.recv_timeout(Duration::from_millis(500));
    assert_eq!(told, Err(RecvTimeoutError::Timeout), "nothing to tell whoever is signed in by then");
    assert_eq!(library.queue().expect("queue"), elea_library::Queue::default());
}

#[test]
fn a_refresh_that_ends_after_signing_out_brings_nothing_back() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let (answer, asked, go) = held_back(ResponseTemplate::new(200).set_body_json(json!([])));
    runtime.block_on(Mock::given(path("/api/albums")).respond_with(answer).with_priority(1).mount(&server));
    library.refresh();
    asked.recv_timeout(Duration::from_secs(10)).expect("on its way");

    library.sign_out().expect("sign out");
    drop(go);

    let ended = wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    assert_eq!(ended, Event::RefreshFinished);
    assert_eq!(library.timeline(&Scope::Library).expect("timeline").len(), 0);
}

/// The files and rows the library keeps of what it fetched beyond the timeline.
fn kept(directory: &tempfile::TempDir) -> Vec<String> {
    let paths = paths(directory);
    let mut kept = Vec::new();
    let mut directories = vec![paths.cache];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).expect("directory") {
            let path = entry.expect("entry").path();
            if path.is_dir() { directories.push(path) } else { kept.push(path.display().to_string()) }
        }
    }
    let store = rusqlite::Connection::open(paths.data.join("library.sqlite3")).expect("store");
    for table in ["members", "search_results"] {
        let rows: u32 = store.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0)).expect("rows");
        kept.extend((rows > 0).then(|| format!("{rows} of {table}")));
    }
    kept
}

#[test]
fn what_arrives_after_signing_out_is_not_kept_for_the_next_account() {
    type Fetch = fn(&Library, i64) -> elea_library::Result<()>;
    let image = || ResponseTemplate::new(200).set_body_bytes(jpeg());
    let found = json!({ "assets": { "items": [{ "id": ASSET }], "count": 1, "total": 1 } });
    let members = |fetch: Fetch| {
        let months = json!([{ "timeBucket": "2026-11-01", "count": 1 }]);
        ("timeline/buckets".to_owned(), ResponseTemplate::new(200).set_body_json(months), fetch)
    };
    let cases: [(String, ResponseTemplate, Fetch); 7] = [
        (format!("assets/{ASSET}/thumbnail"), image(), |library, key| library.image(key, ImageSize::Regular).map(drop)),
        (format!("assets/{ASSET}/thumbnail"), image(), |library, key| library.image(key, ImageSize::Full).map(drop)),
        (format!("people/{USER}/thumbnail"), image(), |library, _| library.face(USER).map(drop)),
        (format!("users/{USER}/profile-image"), image(), |library, _| library.picture().map(drop)),
        ("search/smart".to_owned(), ResponseTemplate::new(200).set_body_json(found), |library, _| {
            library.search("snow", "en", 10).map(drop)
        }),
        members(|library, _| {
            library.refresh_members(&Scope::Album(USER.to_owned()));
            Err(elea_library::Error::SignedOut)
        }),
        members(|library, _| {
            library.refresh_members(&Scope::Person(USER.to_owned()));
            Err(elea_library::Error::SignedOut)
        }),
    ];

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    for (address, answer, fetch) in cases {
        let (first, next) = runtime.block_on(async {
            let first = server_without_user().await;
            Mock::given(path("/api/users/me"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "id": USER, "name": "Ada", "email": "ada@example.com",
                    "profileImagePath": "picture.jpg", "profileChangedAt": "2026-11-01T00:00:00Z"
                })))
                .mount(&first)
                .await;
            (first, server().await)
        });
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = signed_in(&first, &directory, false);
        let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
        let (held, asked, go) = held_back(answer);
        runtime
            .block_on(Mock::given(path(format!("/api/{address}"))).respond_with(held).with_priority(1).mount(&first));

        std::thread::scope(|scope| {
            let fetching = scope.spawn(|| fetch(&library, key));
            asked.recv_timeout(Duration::from_secs(10)).expect("on its way");
            library.sign_out().expect("sign out");
            library.sign_in(&next.uri(), "the-key", false).expect("the next account");
            wait_for(&events, |event| *event == Event::RefreshFinished);
            drop(go);
            let fetched = fetching.join().expect("no panic");
            assert!(matches!(fetched, Err(elea_library::Error::SignedOut)), "{address}: {fetched:?}");
        });
        // What runs in the background says nothing when it drops its answer.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(kept(&directory), Vec::<String>::new(), "{address}");
        assert_eq!(library.timeline(&Scope::Library).expect("timeline").len(), 1, "of the next account");
    }
}

#[test]
fn queued_changes_survive_a_restart() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let away = Away::mount(&runtime, &server);
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in(&server.uri(), "the-key", false).expect("sign in");
    wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    library.set_favorite(&[key], true).expect("favorite");
    wait_for_queue(&library, &events, |queue| queue.held_up.is_some());
    drop(library);
    away.back.store(true, Ordering::SeqCst);
    away.asked.try_iter().for_each(drop);

    let (reopened, events) = open(&paths(&directory), &secrets);
    assert_eq!(reopened.timeline(&Scope::Favorites).expect("favorites").len(), 1);
    wait_for_queue(&reopened, &events, |queue| queue.pending == 0);
    away.wait_until_asked();
}

#[test]
fn an_account_whose_key_was_lost_leaves_nothing_to_the_next() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (first, next) = runtime.block_on(async { (server().await, server().await) });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&first, &directory, false);
    Away::mount(&runtime, &first);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    library.set_favorite(&[key], true).expect("favorite");
    wait_for_queue(&library, &events, |queue| queue.held_up.is_some());
    drop(library);

    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    assert!(library.account().is_none());
    library.sign_in(&next.uri(), "the-key", false).expect("the next account");
    assert_eq!(library.queue().expect("queue").pending, 0, "the change was not meant for this server");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(library.timeline(&Scope::Favorites).expect("favorites").len(), 0);
}

#[test]
fn a_read_only_account_changes_nothing() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        Mock::given(method("PUT")).respond_with(ResponseTemplate::new(204)).expect(0).mount(&server).await;
        Mock::given(method("DELETE")).respond_with(ResponseTemplate::new(204)).expect(0).mount(&server).await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, _events) = signed_in(&server, &directory, true);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    let refused = [
        library.set_favorite(&[key], true),
        library.trash(&[key]),
        library.empty_trash(),
        library.set_description(key, "Snow"),
    ];
    for result in refused {
        assert_eq!(result.map_err(|error| error.kind()), Err(elea_library::ErrorKind::ReadOnly));
    }
    assert_eq!(library.timeline(&Scope::Library).expect("unchanged").len(), 1);
    assert_eq!(library.queue().expect("queue").pending, 0);

    library.sign_out().expect("sign out");
    assert!(matches!(library.set_favorite(&[key], true), Err(elea_library::Error::SignedOut)));
    runtime.block_on(server.verify());
}

#[test]
fn details_show_a_description_on_its_way_to_the_server() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        Mock::given(method("PUT"))
            .and(path("/api/assets"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    library.set_description(key, "Snow on the hills").expect("describe");
    wait_for_queue(&library, &events, |queue| queue.held_up.is_some());
    assert_eq!(library.details(key).expect("details").asset.description.as_deref(), Some("Snow on the hills"));
    library.set_description(key, " ").expect("clear");
    assert_eq!(library.details(key).expect("details").asset.description, None);
}

#[test]
fn an_immich_account_has_no_libraries() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(server());
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, _events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    let refused = library.move_to_library(&[key], true).expect_err("no libraries");
    assert_eq!(refused.kind(), elea_library::ErrorKind::Unsupported);
    assert_eq!(library.whereabouts(&[key]).expect("whereabouts"), elea_library::Whereabouts::default());
    assert_eq!(library.household().expect("household"), elea_library::Household::default());
    let refused = library.create_shared_library("Family").expect_err("no libraries");
    assert_eq!(refused.kind(), elea_library::ErrorKind::Unsupported);
    assert_eq!(library.queue().expect("queue").pending, 0);
}

#[test]
fn an_undo_in_an_album_on_immich_is_the_opposite_change() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = server().await;
        for verb in ["PUT", "DELETE"] {
            Mock::given(method(verb))
                .and(path(format!("/api/albums/{USER}/assets")))
                .and(body_json(json!({ "ids": [ASSET] })))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!([{ "id": ASSET, "success": true, "error": null }])),
                )
                .expect(1)
                .mount(&server)
                .await;
        }
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = signed_in(&server, &directory, false);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;

    let added = library.add_to_album(USER, &[key]).expect("add");
    assert_eq!(added.count, 1);
    library.undo_in_album(&added.undo).expect("undo");
    assert_eq!(library.remove_from_album(USER, &[key]).expect("nothing to take out").count, 0);

    wait_for_queue(&library, &events, |queue| queue.pending == 0);
    runtime.block_on(server.verify());
}
