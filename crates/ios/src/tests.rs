use std::collections::HashMap;
use std::io::Cursor;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const DEVICE: &str = "Anna's iPhone";

#[derive(Default)]
struct MemoryVault {
    kept: Mutex<HashMap<String, String>>,
    is_locked: bool,
}

impl MemoryVault {
    fn opened(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, String>>, VaultError> {
        if self.is_locked {
            return Err(VaultError::Failed { details: "locked".into() });
        }
        Ok(self.kept.lock().expect("lock"))
    }
}

impl Vault for MemoryVault {
    fn load(&self, account: String) -> Result<Option<String>, VaultError> {
        Ok(self.opened()?.get(&account).cloned())
    }

    fn save(&self, account: String, secret: String) -> Result<(), VaultError> {
        self.opened()?.insert(account, secret);
        Ok(())
    }

    fn delete(&self, account: String) -> Result<(), VaultError> {
        self.opened()?.remove(&account);
        Ok(())
    }
}

struct Ear(Mutex<Sender<Event>>);

impl Listener for Ear {
    fn heard(&self, event: Event) {
        let _ = self.0.lock().expect("lock").send(event);
    }
}

struct NoBrowser;

impl Browser for NoBrowser {
    fn show(&self, page: String) {
        panic!("{page} should not open");
    }
}

struct App {
    engine: Engine,
    events: Receiver<Event>,
    directory: tempfile::TempDir,
}

impl App {
    fn open(vault: &Arc<MemoryVault>) -> Self {
        Self::open_in(tempfile::tempdir().expect("temp dir"), vault)
    }

    fn open_in(directory: tempfile::TempDir, vault: &Arc<MemoryVault>) -> Self {
        let (sender, events) = channel();
        let folder = |name: &str| directory.path().join(name).to_str().expect("a path of text").to_owned();
        let vault: Arc<dyn Vault> = Arc::clone(vault) as _;
        let engine = Engine::open(folder("data"), folder("cache"), vault, Arc::new(Ear(Mutex::new(sender))));
        Self { engine: engine.expect("open"), events, directory }
    }

    fn sign_in(&self, server: &str) -> Result<(), Problem> {
        self.engine.sign_in(server.into(), "anna".into(), "a password".into(), DEVICE.into())
    }

    fn wait_for(&self, wanted: impl Fn(&Event) -> bool) -> Event {
        loop {
            let event = self.events.recv_timeout(Duration::from_secs(10)).expect("event in time");
            if wanted(&event) {
                return event;
            }
        }
    }
}

struct Server {
    runtime: tokio::runtime::Runtime,
    mock: MockServer,
}

impl Server {
    fn start() -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let mock = runtime.block_on(MockServer::start());
        Self { runtime, mock }
    }

    fn answers(&self, verb: &str, at: &str, answer: ResponseTemplate) {
        let answer = Mock::given(method(verb)).and(path(at)).respond_with(answer);
        self.runtime.block_on(answer.mount(&self.mock));
    }

    fn with_info(needs_setup: bool) -> Self {
        let server = Self::start();
        let info = json!({ "version": "0.6.0", "needsSetup": needs_setup, "passkeys": true });
        server.answers("GET", "/api/server", ResponseTemplate::new(200).set_body_json(info));
        server
    }

    /// Takes sign-ins of Anna and has nothing to sync.
    fn of_anna() -> Self {
        let server = Self::with_info(false);
        let id = "0197a5f2-7c1b-7000-8000-000000000001";
        let device = json!({ "deviceId": id, "token": "the token" });
        server.answers("POST", "/api/auth/device", ResponseTemplate::new(200).set_body_json(device));
        let me = json!({ "id": id, "username": "anna", "name": "Anna", "isAdmin": false, "personalLibraryId": id });
        server.answers("GET", "/api/me", ResponseTemplate::new(200).set_body_json(me));
        server
    }
}

#[test]
fn a_server_is_checked_before_anyone_signs_in() {
    let app = App::open(&Arc::default());
    let check = |server: &str| app.engine.check_server(server.into());
    assert_eq!(check(&Server::with_info(false).mock.uri()), Ok(()));
    assert_eq!(check(&Server::with_info(true).mock.uri()), Err(Problem::NeedsSetup));
    assert_eq!(check(&Server::start().mock.uri()), Err(Problem::NotElea));
    // Nothing listens on the port reserved for that.
    assert_eq!(check("http://127.0.0.1:9"), Err(Problem::UnreachableNearby));
}

#[test]
fn an_address_that_cannot_be_one_says_why() {
    let app = App::open(&Arc::default());
    for (server, problem) in [
        ("", Problem::AddressEmpty),
        ("photos example com", Problem::AddressMalformed),
        ("ftp://photos.example.com", Problem::AddressScheme),
        ("http://photos.example.com", Problem::AddressPlainHttp),
        ("https://anna:secret@photos.example.com", Problem::AddressCredentials),
        ("https://photos.example.com/?a=b", Problem::AddressQuery),
    ] {
        assert_eq!(app.engine.check_server(server.into()), Err(problem.clone()));
        assert_eq!(app.sign_in(server), Err(problem.clone()));
        let browser = Arc::new(NoBrowser);
        let signed_in = app.engine.sign_in_with_browser(server.into(), DEVICE.into(), "a".into(), "b".into(), browser);
        assert_eq!(signed_in, Err(problem));
    }
}

#[test]
fn signs_in_stays_signed_in_and_signs_out() {
    let server = Server::of_anna();
    let vault = Arc::default();
    let app = App::open(&vault);
    assert_eq!(app.engine.account(), None);
    app.sign_in(&server.mock.uri()).expect("sign in");
    app.wait_for(|event| *event == Event::AccountChanged);
    let account = Account {
        server: format!("{}/", server.mock.uri()),
        name: "Anna".into(),
        username: "anna".into(),
        is_expired: false,
    };
    assert_eq!(app.engine.account(), Some(account.clone()));
    assert_eq!(vault.kept.lock().expect("lock").values().collect::<Vec<_>>(), ["the token"]);
    assert_eq!((app.engine.photos(), app.engine.unsent_changes()), (Ok(Vec::new()), Ok(0)));
    // The server knows no sync.
    app.wait_for(|event| matches!(event, Event::RefreshFailed { .. }));

    let App { engine, directory, .. } = app;
    drop(engine);
    let app = App::open_in(directory, &vault);
    assert_eq!(app.engine.account(), Some(account.clone()));

    // The server answers the devices with an error of its own, so it still knows this one.
    server.answers("DELETE", "/api/devices/0197a5f2-7c1b-7000-8000-000000000001", ResponseTemplate::new(503));
    assert_eq!(app.engine.sign_out(), Err(Problem::UnreachableNearby));
    assert_eq!(app.engine.account(), Some(account));

    server.runtime.block_on(server.mock.reset());
    server.answers("DELETE", "/api/devices/0197a5f2-7c1b-7000-8000-000000000001", ResponseTemplate::new(204));
    app.engine.sign_out().expect("sign out");
    assert_eq!(app.engine.account(), None);
    assert!(vault.kept.lock().expect("lock").is_empty());
}

const DEVICE_ID: &str = "0197a5f2-7c1b-7000-8000-000000000001";

#[test]
fn a_photo_of_the_phone_is_backed_up() {
    let server = Server::of_anna();
    let app = App::open(&Arc::default());
    let backup = app.engine.backup();
    assert_eq!(backup.status(), Err(Problem::Expired), "nobody is signed in");
    app.sign_in(&server.mock.uri()).expect("sign in");

    let settings = BackupSettings { is_on: true, ..backup.settings().expect("settings") };
    assert!(settings.screenshots && !settings.photos_over_mobile);
    backup.set_settings(settings).expect("settings");
    assert_eq!(backup.settings(), Ok(settings));
    let asset = |id: &str| PhoneAsset {
        local_id: id.into(),
        is_video: false,
        is_screenshot: false,
        created: 1_700_000_000_000,
        modified: 1,
    };
    backup.replace(vec![asset("a"), asset("b")], vec![1]).expect("replace");
    backup.update(vec![asset("c")], vec!["b".into()], vec![2]).expect("update");
    assert_eq!(backup.seen(), Ok(Some(vec![2])));
    backup.is_unreadable("c".into()).expect("unreadable");
    let wish = Wish { photos: true, videos: true, in_cloud: false, backlog: false };
    let waiting = WaitingAsset { local_id: "a".into(), is_video: false, is_in_cloud: false };
    assert_eq!(backup.next(wish, 10), Ok(vec![waiting]));

    let told = json!({ "deletedFilesForgottenAt": null });
    server.answers("PUT", "/api/devices/current/backup", ResponseTemplate::new(200).set_body_json(told));
    backup.begin().expect("begin");
    let files = vec![PhoneFile { role: FileRole::Photo, name: "a.heic".into() }];
    assert_eq!(backup.list("a".into(), files), Ok(vec![FileRole::Photo]));
    let missing = json!({ "items": [{ "localId": "a", "role": "photo", "found": null, "deleted": false }] });
    server.answers("POST", "/api/uploads/check", ResponseTemplate::new(200).set_body_json(missing));
    backup.recognise(vec!["a".into()]).expect("recognise");
    assert_eq!(backup.next(wish, 10).expect("next").len(), 1, "nobody sent it");
    let access = backup.access().expect("access");
    assert_eq!(access.uploads, format!("{}/api/uploads", server.mock.uri()));
    assert_eq!(access.authorization, "Bearer the token");
    assert!(!format!("{access:?}").contains("the token"));
    let read = ReadFile { local_id: "a".into(), role: FileRole::Photo, sha256: "0".repeat(64), bytes: 5 };
    let verdicts = backup.offer(vec![read]).expect("offer");
    let [Verdict::Send { upload }] = &verdicts[..] else { panic!("{verdicts:?}") };
    assert_eq!((upload.id.as_str(), upload.method.as_str()), (format!("{DEVICE_ID}/1").as_str(), "POST"));
    assert_eq!(upload.url, format!("{}/api/uploads", server.mock.uri()));
    assert_eq!((upload.offset, upload.length), (0, 5));
    assert_eq!(upload.headers["authorization"], "Bearer the token");
    assert_eq!(upload.headers["elea-filename"], "a.heic");
    assert!(!format!("{upload:?}").contains("the token"));
    assert_eq!(backup.keep_sending(vec![upload.id.clone(), "x/1".into()]), Ok(vec!["x/1".into()]));

    let refused = br#"{"error":"unsupported_media","message":""}"#;
    let answer = Answer { status: 415, retry_after: None, body: refused.to_vec() };
    assert_eq!(backup.answered(upload.id.clone(), Some(answer)), Ok(None));
    let failure = FailedFile {
        local_id: "a".into(),
        role: FileRole::Photo,
        name: "a.heic".into(),
        reason: "unsupported_media".into(),
    };
    assert_eq!(backup.failures(), Ok(vec![failure]));
    let status = backup.status().expect("status");
    assert_eq!((status.failed, status.photos_left), (1, 1));
    backup.report().expect("report");
    backup.retry(Some("a".into())).expect("retry");
    assert_eq!(backup.failures(), Ok(Vec::new()));

    backup.is_in_cloud("a".into()).expect("cloud");
    backup.wake().expect("wake");
    assert_eq!(backup.next(wish, 10).expect("next").len(), 1, "the one that could not be read");
    backup.is_gone("c".into()).expect("gone");
    assert_eq!(backup.next(wish, 10), Ok(Vec::new()));
}

const PHOTO: &str = "0197a5f2-7c1b-7000-8000-0000000000aa";

/// Anna's library with one photo in it, taken in Munich.
fn with_photo() -> Server {
    let server = Server::of_anna();
    let id = "0197a5f2-7c1b-7000-8000-000000000001";
    let place = json!({
        "id": 1, "city": "Munich", "region": "Bavaria", "countryCode": "DE", "latitude": 48.1, "longitude": 11.6, "de": { "city": "München", "region": "Bayern" },
    });
    let mut photo = json!({
        "id": PHOTO, "libraryId": id, "contributorId": id, "kind": "image", "place": place,
        "capture": { "local": "2026-12-24T18:30:00.000000000", "offsetSeconds": 3600, "source": "offset" },
        "width": 400, "height": 200, "durationMs": null, "livePhoto": true, "cameraPhoto": true, "favourite": false,
        "archived": false, "caption": null, "trashedAt": null, "trashedBy": null, "display": "processed",
        "primaryResourceId": id, "stackId": null, "thumbhash": null, "createdAt": "2026-12-24T20:00:00Z",
        "resources": [{
            "id": id, "role": "photo", "sha256": "00", "size": 1234, "originalFilename": "IMG_1.HEIC",
            "mimeType": "image/heic", "width": 400, "height": 200, "durationMs": null, "cameraRaw": false,
            "createdAt": "2026-12-24T20:00:00Z",
        }],
    });
    let sync = json!({
        "users": [], "libraries": [{ "id": id, "kind": "personal", "name": null, "members": [] }], "stacks": [],
        "assets": [photo], "albums": [], "albumAssets": [], "tombstones": [], "cursor": "1", "hasMore": false,
        "trashDays": 30,
    });
    photo["contributor"] = json!({ "id": id, "name": "Anna" });
    photo["camera"] = json!({ "make": "Apple", "model": "iPhone 18 Pro", "lens": null });
    photo["keys"] = json!([]);
    photo["faces"] = json!([]);
    for (address, answer) in [
        ("me/notices", json!({ "notices": [], "unseen": 0, "alerts": [], "hasMore": false })),
        ("me/notice-settings", json!({ "trashed": true })),
        ("me/contribution-rules", json!({ "rules": [] })),
        ("presets", json!([])),
        ("libraries/shared/invitations", json!([])),
        ("sync", sync),
        (&format!("assets/{PHOTO}"), photo),
    ] {
        server.answers("GET", &format!("/api/{address}"), ResponseTemplate::new(200).set_body_json(answer));
    }
    server
}

#[test]
fn a_photo_shows_with_its_picture_and_what_is_known_of_it() {
    let server = with_photo();
    let app = App::open(&Arc::default());
    app.sign_in(&server.mock.uri()).expect("sign in");
    app.wait_for(|event| match event {
        Event::RefreshFailed { problem } => panic!("{problem}"),
        event => *event == Event::RefreshFinished,
    });
    let photo = app.engine.photos().expect("photos").pop().expect("a photo");
    let christmas = 1_798_137_000;
    assert_eq!((photo.taken, photo.ratio, photo.is_live, photo.is_favorite), (christmas, 2.0, true, false));
    let key = photo.key;

    assert_eq!(app.engine.kept_picture(key, PictureSize::Tile), Ok(None));
    assert!(matches!(app.engine.picture(key, PictureSize::Tile), Err(Problem::Failed { .. })));
    let mut jpeg = Cursor::new(Vec::new());
    image::RgbImage::new(8, 4).write_to(&mut jpeg, image::ImageFormat::Jpeg).expect("a picture");
    let picture = ResponseTemplate::new(200).set_body_raw(jpeg.into_inner(), "image/jpeg");
    server.answers("GET", &format!("/api/assets/{PHOTO}/thumbnail"), picture);
    let picture = app.engine.picture(key, PictureSize::Tile).expect("the picture");
    assert_eq!((picture.width, picture.height, picture.pixels.clone()), (8, 4, [0, 0, 0, 255].repeat(32)));
    assert_eq!((picture.version, picture.stands_in), (photo.version, false));
    assert_eq!(app.engine.kept_picture(key, PictureSize::Tile), Ok(Some(picture)));

    let details = app.engine.details(key).expect("details");
    assert_eq!((details.file_name.as_str(), details.file_size), ("IMG_1.HEIC", Some(1234)));
    assert_eq!(details.camera.as_deref(), Some("Apple iPhone 18 Pro"));
    assert_eq!(details.contributor, None);
    let place = details.place.expect("a place");
    assert_eq!((place.city.as_str(), place.german_city.as_deref()), ("Munich", Some("München")));

    app.engine.set_video_codecs("h264,hevc".into());
    let (video, motion) = (app.engine.video_address(key), app.engine.motion_address(key));
    assert!(video.expect("an address").starts_with("http://127.0.0.1:"));
    assert!(motion.expect("an address").is_some());

    app.engine.set_favorite(vec![key], true).expect("favourite");
    assert!(app.engine.photos().expect("photos")[0].is_favorite);
    app.engine.trash(vec![key]).expect("trash");
    assert_eq!(app.engine.photos(), Ok(Vec::new()));
}

#[test]
fn a_wrong_password_is_told_apart() {
    let server = Server::with_info(false);
    let refusal = json!({ "error": "invalid_credentials", "message": "x" });
    server.answers("POST", "/api/auth/device", ResponseTemplate::new(401).set_body_json(refusal));
    let app = App::open(&Arc::default());
    assert_eq!(app.sign_in(&server.mock.uri()), Err(Problem::WrongCredentials));
    assert_eq!(app.engine.account(), None);
}

#[test]
fn without_the_keychain_nobody_is_signed_in() {
    let server = Server::of_anna();
    let app = App::open(&Arc::new(MemoryVault { is_locked: true, ..MemoryVault::default() }));
    assert_eq!(app.sign_in(&server.mock.uri()), Err(Problem::NotStored));
    assert_eq!(app.engine.account(), None);
}

#[test]
fn a_sign_in_with_the_browser_can_be_cancelled() {
    struct Page(Mutex<Sender<String>>);
    impl Browser for Page {
        fn show(&self, page: String) {
            self.0.lock().expect("lock").send(page).expect("someone waits");
        }
    }

    let server = Server::with_info(false);
    let started = ResponseTemplate::new(200).set_body_json(json!({ "url": "/sign-in/app/abc" }));
    server.answers("POST", "/api/auth/app-sign-ins", started);
    let app = App::open(&Arc::default());
    let (sender, pages) = channel();
    let browser = Arc::new(Page(Mutex::new(sender)));
    let signed_in = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let (done, refused) = ("Done".into(), "Refused".into());
            app.engine.sign_in_with_browser(server.mock.uri(), DEVICE.into(), done, refused, browser)
        });
        let page = pages.recv_timeout(Duration::from_secs(10)).expect("a page");
        assert_eq!(page, format!("{}/sign-in/app/abc", server.mock.uri()));
        app.engine.cancel_browser_sign_in();
        waiting.join().expect("no panic")
    });
    assert_eq!(signed_in, Err(Problem::Cancelled));
}

#[test]
fn what_the_app_shows_nothing_for_is_not_told() {
    assert_eq!(told(LibraryEvent::PresetsChanged), None);
    let failed = LibraryEvent::RefreshFailed(elea_library::ErrorKind::SignedOut, String::new());
    assert_eq!(told(failed), Some(Event::RefreshFailed { problem: Problem::Expired }));
}
