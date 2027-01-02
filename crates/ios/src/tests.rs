use std::collections::HashMap;
use std::io::Cursor;
use std::marker::PhantomData;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

mod edits;
mod people;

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

struct App<'server> {
    engine: Engine,
    events: Receiver<Event>,
    directory: tempfile::TempDir,
    /// A server that was let go of answers the next test under the same address.
    server: PhantomData<&'server Server>,
}

impl App<'_> {
    fn open(vault: &Arc<MemoryVault>) -> Self {
        Self::open_in(tempfile::tempdir().expect("temp dir"), vault)
    }

    fn open_in(directory: tempfile::TempDir, vault: &Arc<MemoryVault>) -> Self {
        let (sender, events) = channel();
        let folder = |name: &str| directory.path().join(name).to_str().expect("a path of text").to_owned();
        let vault: Arc<dyn Vault> = Arc::clone(vault) as _;
        let engine = Engine::open(folder("data"), folder("cache"), vault, Arc::new(Ear(Mutex::new(sender))));
        Self { engine: engine.expect("open"), events, directory, server: PhantomData }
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
        server.tell_info(needs_setup);
        server
    }

    fn tell_info(&self, needs_setup: bool) {
        let info = json!({ "version": "0.6.0", "needsSetup": needs_setup, "passkeys": true });
        self.answers("GET", "/api/server", ResponseTemplate::new(200).set_body_json(info));
    }

    /// Takes sign-ins of Anna and has nothing to sync.
    fn of_anna() -> Self {
        let server = Self::start();
        server.know_anna();
        server
    }

    fn know_anna(&self) {
        self.tell_info(false);
        let id = "0197a5f2-7c1b-7000-8000-000000000001";
        let device = json!({ "deviceId": id, "token": "the token" });
        self.answers("POST", "/api/auth/device", ResponseTemplate::new(200).set_body_json(device));
        let me = json!({ "id": id, "username": "anna", "name": "Anna", "isAdmin": false, "personalLibraryId": id });
        self.answers("GET", "/api/me", ResponseTemplate::new(200).set_body_json(me));
        // Nothing changes meanwhile, which the server would tell of.
        self.answers("GET", "/api/events", ResponseTemplate::new(200).set_delay(Duration::from_secs(3600)));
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
    assert_eq!((app.engine.photos(PhotoScope::Library), app.engine.unsent_changes()), (Ok(Vec::new()), Ok(0)));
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
    let waiting = WaitingAsset { local_id: "a".into(), is_video: false, is_in_cloud: false, is_backlog: false };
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
    with_edited(&json!(null))
}

/// The same with an edit.
fn with_edited(edit: &Value) -> Server {
    with_faces_in(edit, &[], &[], &[])
}

/// The only photo, with such an edit, as the sync has it.
fn photo_with(edit: &Value) -> Value {
    let id = "0197a5f2-7c1b-7000-8000-000000000001";
    let place = json!({
        "id": 1, "city": "Munich", "region": "Bavaria", "countryCode": "DE", "latitude": 48.1, "longitude": 11.6, "de": { "city": "München", "region": "Bayern" },
    });
    json!({
        "id": PHOTO, "libraryId": id, "contributorId": id, "kind": "image", "place": place,
        "capture": { "local": "2026-12-24T18:30:00.000000000", "offsetSeconds": 3600, "source": "offset" },
        "width": 400, "height": 200, "durationMs": null, "livePhoto": true, "cameraPhoto": true, "favourite": false,
        "archived": false, "caption": null, "trashedAt": null, "trashedBy": null, "display": "processed",
        "primaryResourceId": id, "stackId": null, "edit": edit, "thumbhash": null, "createdAt": "2026-12-24T20:00:00Z",
        "resources": [{
            "id": id, "role": "photo", "sha256": "00", "size": 1234, "originalFilename": "IMG_1.HEIC",
            "mimeType": "image/heic", "width": 400, "height": 200, "durationMs": null, "cameraRaw": false,
            "createdAt": "2026-12-24T20:00:00Z",
        }],
    })
}

/// What the sync has beside the photo.
fn synced(photo: &Value, people: &[Value], faces: &[Value]) -> Value {
    let id = "0197a5f2-7c1b-7000-8000-000000000001";
    json!({
        "users": [], "libraries": [{ "id": id, "kind": "personal", "name": null, "members": [] }], "stacks": [],
        "assets": [photo], "albums": [], "albumAssets": [], "people": people, "faces": faces, "tombstones": [], "cursor": "1", "hasMore": false,
        "trashDays": 30,
    })
}

/// The same with these people in the library, the faces the sync has of them and what the server knows of each face.
fn with_faces_in(edit: &Value, people: &[Value], faces: &[Value], known: &[Value]) -> Server {
    let server = Server::of_anna();
    tell(&server, edit, people, faces, known);
    // What the app changes waits, else the store would take back what the server refuses.
    server.answers("POST", "/api/commands", ResponseTemplate::new(503));
    server
}

/// Has the server tell all that.
fn tell(server: &Server, edit: &Value, people: &[Value], faces: &[Value], known: &[Value]) {
    let id = "0197a5f2-7c1b-7000-8000-000000000001";
    let mut photo = photo_with(edit);
    let sync = synced(&photo, people, faces);
    photo["contributor"] = json!({ "id": id, "name": "Anna" });
    photo["camera"] = json!({ "make": "Apple", "model": "iPhone 18 Pro", "lens": null });
    photo["keys"] = json!([]);
    photo["faces"] = json!(known);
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
}

/// The app after its first sign-in and refresh.
fn refreshed(server: &Server) -> App<'_> {
    let app = App::open(&Arc::default());
    app.sign_in(&server.mock.uri()).expect("sign in");
    app.wait_for(|event| match event {
        Event::RefreshFailed { problem } => panic!("{problem}"),
        event => *event == Event::RefreshFinished,
    });
    app
}

fn only_photo(app: &App) -> i64 {
    app.engine.photos(PhotoScope::Library).expect("photos")[0].key
}

#[test]
fn a_photo_shows_with_its_picture_and_what_is_known_of_it() {
    let server = with_photo();
    let app = refreshed(&server);
    let photo = app.engine.photos(PhotoScope::Library).expect("photos").pop().expect("a photo");
    let christmas = 1_798_137_000;
    assert_eq!((photo.taken, photo.ratio, photo.is_live, photo.is_favorite), (christmas, 2.0, true, false));
    let key = photo.key;

    assert_eq!(app.engine.kept_picture(key, PictureSize::Tile), Ok(None));
    assert!(matches!(app.engine.picture(key, PictureSize::Tile), Err(Problem::Failed { .. })));
    server.answers("GET", &format!("/api/assets/{PHOTO}/thumbnail"), drawn([0; 3]));
    let picture = app.engine.picture(key, PictureSize::Tile).expect("the picture");
    assert_eq!((picture.width, picture.height, picture.pixels.clone()), (8, 4, [0, 0, 0, 255].repeat(32)));
    assert_eq!((picture.version, picture.stands_in), (photo.version, false));
    assert_eq!(app.engine.kept_picture(key, PictureSize::Tile), Ok(Some(picture)));

    let details = app.engine.details(key, None).expect("details");
    assert_eq!((details.file_name.as_deref(), details.file_size), (Some("IMG_1.HEIC"), Some(1234)));
    assert_eq!(details.camera.as_deref(), Some("Apple iPhone 18 Pro"));
    assert_eq!(details.contributor, None);
    let place = details.place.expect("a place");
    assert_eq!((place.city.as_str(), place.german_city.as_deref()), ("Munich", Some("München")));

    app.engine.set_video_codecs("h264,hevc".into());
    let (video, motion) = (app.engine.video_address(key), app.engine.motion_address(key));
    assert!(video.expect("an address").starts_with("http://127.0.0.1:"));
    assert!(motion.expect("an address").is_some());

    app.engine.set_favorite(vec![key], true).expect("favourite");
    assert!(app.engine.photos(PhotoScope::Library).expect("photos")[0].is_favorite);
    assert_eq!(app.engine.with_stacks(vec![key], PhotoScope::Library), Ok(vec![key]));
    assert_eq!(
        app.engine.with_stacks(vec![key], PhotoScope::Album { id: "0197a5f2-7c1b-7000-8000-0000000000bb".into() }),
        Ok(vec![key])
    );
    app.engine.trash(vec![key]).expect("trash");
    assert_eq!(app.engine.photos(PhotoScope::Library), Ok(Vec::new()));
}

/// As a small picture on the server.
fn drawn(colour: [u8; 3]) -> ResponseTemplate {
    pictured((8, 4), colour)
}

fn pictured((width, height): (u32, u32), colour: [u8; 3]) -> ResponseTemplate {
    let mut jpeg = Cursor::new(Vec::new());
    let picture = image::RgbImage::from_pixel(width, height, image::Rgb(colour));
    picture.write_to(&mut jpeg, image::ImageFormat::Jpeg).expect("a picture");
    ResponseTemplate::new(200).set_body_raw(jpeg.into_inner(), "image/jpeg")
}

#[test]
fn a_photo_with_a_mask_of_its_subject_shows_as_the_server_has_it() {
    let edit = |mask: Value| {
        let whole = json!({ "left": 0, "top": 0, "width": 1, "height": 1 });
        json!({
            "settings": {
                "mirrored": false, "quarterTurns": 0, "straighten": 0, "crop": whole, "masks": [mask],
            },
            "state": "pending", "rendering": null,
        })
    };
    let subject = json!({ "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": 5 } });
    let all = json!({ "gradient": { "from": [2, 0], "to": [3, 0] }, "adjustments": { "exposure": 5 } });
    let shown = |mask: Value| {
        let server = with_edited(&edit(mask));
        server.answers("GET", &format!("/api/assets/{PHOTO}/thumbnail"), drawn([100; 3]));
        let app = refreshed(&server);
        let key = app.engine.photos(PhotoScope::Library).expect("photos").pop().expect("a photo").key;
        app.engine.picture(key, PictureSize::Tile).expect("the picture").pixels[0]
    };
    assert!(shown(subject).abs_diff(100) < 3);
    assert!(shown(all) > 200, "others are drawn here until the server has done it");
}

#[test]
fn an_album_is_made_filled_and_deleted() {
    let server = with_photo();
    let app = refreshed(&server);
    let key = app.engine.photos(PhotoScope::Library).expect("photos")[0].key;
    let id = app.engine.create_album("Lake".into()).expect("create");
    let album = || app.engine.albums().expect("albums").into_iter().find(|album| album.id == id).expect("the album");
    let made = Album {
        id: id.clone(),
        name: "Lake".into(),
        count: 0,
        cover: None,
        is_cover_chosen: false,
        role: AlbumRole::Owner,
        owner: None,
        members: 0,
        is_smart: false,
        lacks_criteria: false,
        is_read: true,
    };
    assert_eq!(album(), made);

    let added = app.engine.add_to_album(id.clone(), vec![key]).expect("add");
    assert_eq!(added.count, 1);
    assert_eq!(app.engine.add_to_album(id.clone(), vec![key]).expect("add").count, 0, "it is there already");
    assert_eq!((album().count, album().cover), (1, Some(key)));
    let photos = app.engine.photos(PhotoScope::Album { id: id.clone() }).expect("photos");
    assert_eq!((photos[0].key, photos[0].is_removable, photos[0].is_album_only), (key, true, false));
    app.engine.set_album_cover(id.clone(), Some(key)).expect("cover");
    assert!(album().is_cover_chosen);
    app.engine.set_album_cover(id.clone(), None).expect("cover");
    assert!(!album().is_cover_chosen);

    assert_eq!(app.engine.remove_from_album(id.clone(), vec![key]).expect("remove").count, 1);
    assert_eq!(app.engine.photos(PhotoScope::Album { id: id.clone() }), Ok(Vec::new()));
    assert_eq!(app.engine.photos(PhotoScope::Library).expect("photos").len(), 1, "it stays in the library");
    app.engine.undo_in_album(added.undo).expect("undo");
    assert_eq!(app.engine.photos(PhotoScope::Album { id: id.clone() }), Ok(Vec::new()));

    assert_eq!(app.engine.album_order(id.clone()), Ok(AlbumOrder::Oldest));
    for order in [AlbumOrder::Newest, AlbumOrder::Added, AlbumOrder::Oldest] {
        app.engine.set_album_order(id.clone(), order).expect("order");
        assert_eq!(app.engine.album_order(id.clone()), Ok(order));
    }
    app.engine.rename_album(id.clone(), "Sea".into()).expect("rename");
    assert_eq!(album().name, "Sea");
    app.engine.delete_album(id).expect("delete");
    assert_eq!(app.engine.albums(), Ok(Vec::new()));
}

#[test]
fn an_album_of_somebody_else_shows_what_is_only_there() {
    let server = with_photo();
    let id = "0197a5f2-7c1b-7000-8000-0000000000bb";
    let ben = json!({ "id": "0197a5f2-7c1b-7000-8000-0000000000cc", "name": "Ben" });
    let album = json!([{
        "id": id, "name": "Party", "createdAt": "2026-12-01T10:00:00Z", "assetCount": 1, "coverAssetId": null,
        "coverThumbhash": null, "coverInLibrary": false, "coverChosen": false, "owner": ben, "role": "viewer",
        "memberCount": 1, "smart": false, "criteriaGone": false, "newestLocal": "2026-12-24T18:30:00.000000000",
    }]);
    server.answers("GET", "/api/albums", ResponseTemplate::new(200).set_body_json(album));
    let app = refreshed(&server);
    let shown = app.engine.albums().expect("albums").pop().expect("the album");
    assert_eq!((shown.role, shown.owner.as_deref(), shown.is_read), (AlbumRole::Viewer, Some("Ben"), false));

    let read = |wanted: bool| {
        app.engine.open_album(id.into());
        let told = app.wait_for(|event| matches!(event, Event::AlbumRead { .. }));
        let Event::AlbumRead { album, problem } = told else { unreachable!() };
        assert_eq!((album.as_str(), problem.is_none()), (id, wanted));
        app.engine.close_album(id.into());
    };
    read(false);
    let picture = json!({
        "id": "0197a5f2-7c1b-7000-8000-0000000000dd", "kind": "image", "width": 400, "height": 200, "durationMs": null,
        "livePhoto": false, "capturedLocal": "2026-12-24T18:30:00.000000000", "thumbhash": null,
    });
    let item = json!({
        "asset": { "source": "album", "picture": picture, "canDownload": false }, "addedBy": ben, "canRemove": false,
    });
    let page = json!({ "items": [item], "hasMore": false });
    server.answers("GET", &format!("/api/albums/{id}/assets"), ResponseTemplate::new(200).set_body_json(page));
    read(true);
    let photo = app.engine.photos(PhotoScope::Album { id: id.into() }).expect("photos").pop().expect("a photo");
    assert_eq!((photo.is_album_only, photo.is_removable), (true, false));
    let seen = PhotoDetails {
        width: Some(400),
        height: Some(200),
        added_to_album_by: Some("Ben".into()),
        ..PhotoDetails::default()
    };
    assert_eq!(app.engine.details(photo.key, Some(id.into())), Ok(seen));

    assert!(matches!(app.engine.leave_album(id.into()), Err(Problem::Failed { .. })));
    server.answers("DELETE", &format!("/api/albums/{id}/members/{DEVICE_ID}"), ResponseTemplate::new(204));
    app.engine.leave_album(id.into()).expect("leave");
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
    assert_eq!(told(LibraryEvent::GuestsChanged), None);
    let failed = LibraryEvent::RefreshFailed(elea_library::ErrorKind::SignedOut, String::new());
    assert_eq!(told(failed), Some(Event::RefreshFailed { problem: Problem::Expired }));
}

fn searching(text: &str) -> Search {
    Search {
        text: text.into(),
        library: LibraryPart::All,
        is_archived: false,
        is_favorite: false,
        kind: None,
        place: None,
        people: Vec::new(),
        from: None,
        to: None,
        collection: None,
        stars: None,
        is_unrated: false,
        keywords: Vec::new(),
        is_any_keyword: false,
    }
}

#[test]
fn a_search_shows_what_the_server_found_and_says_why() {
    let server = with_photo();
    let app = refreshed(&server);
    let id = app.engine.search_id(searching("sea")).expect("an id");
    let found = |id: &str| {
        json!({
            "id": id, "libraryId": PHOTO, "contributorId": PHOTO, "kind": "image", "aspectRatio": 1.0, "thumbhash": null,
            "capture": null, "durationMs": null, "favourite": false, "livePhoto": false, "raw": false, "stack": null,
        })
    };
    let part = |text: &str, found: bool| json!({ "text": text, "found": found });
    let answer = json!({
        "assets": [found("0197a5f2-7c1b-7000-8000-0000000000ab"), found(PHOTO)], "total": 2, "pictures": "notReady",
        "texts": [{
            "assetId": PHOTO, "keyword": [part("Seaside", true)],
            "rows": [{ "source": "photo", "parts": [part("the ", false), part("sea", true)] }],
        }],
    });
    server.answers("POST", "/api/search", ResponseTemplate::new(200).set_body_json(answer));
    let results = app.engine.search(id.clone(), 100).expect("results");
    let shown = app.engine.photos(PhotoScope::Search { id: id.clone() }).expect("photos");
    let key = app.engine.photos(PhotoScope::Library).expect("photos")[0].key;
    assert_eq!(shown.iter().map(|photo| photo.key).collect::<Vec<_>>(), [key]);
    let part = |text: &str, is_found| TextPart { text: text.into(), is_found };
    let texts = vec![
        FoundText { key, source: TextSource::Photo, parts: vec![part("the ", false), part("sea", true)] },
        FoundText { key, source: TextSource::Keyword, parts: vec![part("Seaside", true)] },
    ];
    assert_eq!(results, SearchResults { total: 2, texts, pictures: PictureSearch::NotReady });
    assert_eq!(app.engine.unknown_results(id.clone()), Ok(1));
    assert_eq!(app.engine.with_stacks(vec![key], PhotoScope::Search { id }), Ok(vec![key]));
}

#[test]
fn why_smart_search_finds_nothing_is_told_apart() {
    for (code, problem) in [
        ("search_disabled", Problem::SearchDisabled),
        ("search_not_ready", Problem::SearchNotReady),
        ("search_unavailable", Problem::SearchUnavailable),
    ] {
        let server = with_photo();
        let app = refreshed(&server);
        let refusal = ResponseTemplate::new(409).set_body_json(json!({ "error": code, "message": "" }));
        server.answers("POST", "/api/search", refusal);
        let id = app.engine.search_id(searching("sea")).expect("an id");
        assert_eq!(app.engine.search(id, 100), Err(problem));
    }
}

#[test]
fn filters_alone_are_answered_here() {
    let server = with_photo();
    let app = refreshed(&server);
    let count = |search: Search| {
        let id = app.engine.search_id(search).expect("an id");
        app.engine.photos(PhotoScope::Search { id }).expect("photos").len()
    };
    let munich = app.engine.places(LibraryPart::All).expect("places").remove(0);
    assert_eq!((munich.place.city.as_str(), munich.place.german_city.as_deref()), ("Munich", Some("München")));
    assert_eq!((munich.place.country.as_deref(), munich.count), (Some("DE"), 1));
    assert_eq!(app.engine.places(LibraryPart::Shared), Ok(Vec::new()));
    // 24 December 2026.
    let christmas = 20_811;
    for (search, expected) in [
        (searching(""), 0),
        (Search { place: Some(munich.id), ..searching("") }, 1),
        (Search { place: Some(munich.id + 1), ..searching("") }, 0),
        (Search { kind: Some(MediaKind::Photo), library: LibraryPart::Personal, ..searching("") }, 1),
        (Search { kind: Some(MediaKind::Video), ..searching("") }, 0),
        (Search { is_favorite: true, ..searching("") }, 0),
        (Search { is_archived: true, ..searching("") }, 0),
        (Search { from: Some(christmas), to: Some(christmas), ..searching("") }, 1),
        (Search { from: Some(christmas + 1), ..searching("") }, 0),
        (Search { to: Some(christmas - 1), ..searching("") }, 0),
        (Search { is_unrated: true, stars: Some(3), ..searching("") }, 1),
        (Search { stars: Some(3), ..searching("") }, 0),
        (Search { keywords: vec!["Zoo".into()], is_any_keyword: true, ..searching("") }, 0),
    ] {
        assert_eq!(count(search.clone()), expected, "{search:?}");
    }
    assert!(matches!(
        app.engine.search_id(Search { people: vec!["nobody".into()], ..searching("") }),
        Err(Problem::Failed { .. })
    ));
    assert!(matches!(
        app.engine.search_id(Search { to: Some(i32::MAX), ..searching("") }),
        Err(Problem::Failed { .. })
    ));
}

#[test]
fn only_filters_that_work_are_offered() {
    let server = with_photo();
    let app = refreshed(&server);
    let offers =
        SearchOffers { has_shared_library: false, has_collections: false, has_contents: false, has_labels: false };
    assert_eq!(app.engine.search_offers(), Ok(offers));
    assert_eq!(app.engine.people(LibraryPart::All), Ok(Vec::new()));
    assert_eq!(app.engine.keywords(), Ok(Vec::new()));
}
