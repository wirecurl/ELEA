//! Helpers for tests that drive the HTTP API through the router.

use std::io;
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, Response, StatusCode, header, request};
use elea_media::{Confine, Limits, Media, Share, Tools, Workplaces};
use elea_protocol::{ResourceRole, SubjectKind};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;
use uuid::Uuid;

use crate::accounts;
use crate::api::router;
use crate::auth::SESSION_COOKIE;
use crate::auth::password;
use crate::codes::CodeReader;
use crate::config::Config;
use crate::derived::Derived;
use crate::error::Error;
use crate::faces::{self, FaceSet, Faces};
use crate::ingest::{ClientFacts, Ingested, Uploader, ingest, ingest_into};
use crate::jobs::Priority;
use crate::ml::{Package, Worker};
use crate::originals;
use crate::originals::identity::MARKER;
use crate::originals::reach::{Pace, Reach};
use crate::proxies::TrustedProxies;
use crate::search::{self, ModelSet, Search};
use crate::space::Room;
use crate::state::AppState;
use crate::store::Store;
use crate::subjects::{self, Subjects};
use crate::text::{self, TextReader, TextSet};

/// The size of the volume the test servers see.
const VOLUME: u64 = 1000 << 30;
pub const PASSWORD: &str = "correct horse battery";

/// A program of the workspace as `cargo test --workspace` builds it: in a directory above that of the test binary; how
/// far above is cargo's own affair.
fn built(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary");
    let program = exe.ancestors().map(|dir| dir.join(name)).find(|path| path.is_file());
    program.unwrap_or_else(|| panic!("`cargo build --workspace` builds {name}"))
}

pub fn elea_ml() -> PathBuf {
    built("elea-ml")
}

/// The media tools, confined as far as the machine allows it, as a command beside a running server uses them.
pub fn media() -> Media {
    media_in(Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() })
}

fn media_in(workplaces: Workplaces) -> Media {
    let confine = Confine::new(built("elea-confine")).expect("the helper runs");
    media_with(confine, workplaces)
}

fn media_with(confine: Confine, workplaces: Workplaces) -> Media {
    Media::new(Tools::default(), Limits::for_resources(None, NonZeroUsize::MIN), confine, workplaces)
}

/// A file of the tiny model in `crates/ml/testdata`.
pub fn test_model(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ml/testdata").join(name)
}

/// The directory `variable` names, which `mise run test:ml` sets.
pub fn measured_dir(variable: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(|| panic!("set {variable}; mise run test:ml does"), PathBuf::from)
}

/// The most memory the process `pid` held at once so far, in MB.
pub fn peak_memory(pid: u32) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).expect("status");
    let kilobytes = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|value| value.trim().strip_suffix("kB"))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .expect("VmHWM");
    kilobytes / 1024
}

/// How the originals of a [`Nas`] are watched: whoever fails on them is the first to notice that they are gone.
pub const UNNOTICED: Pace = Pace {
    check: Duration::from_secs(600),
    recheck: Duration::from_millis(20),
    slow: Duration::from_secs(5),
    patience: Duration::from_secs(20),
};
/// Notices at once, and soon gives up on one that does not answer.
pub const NOTICED: Pace = Pace {
    check: Duration::from_millis(20),
    slow: Duration::from_millis(200),
    patience: Duration::from_secs(1),
    ..UNNOTICED
};

/// The directory of originals of their own, as if it was a network share.
pub struct Nas {
    mounted: PathBuf,
    away: PathBuf,
    reach: Reach,
}

impl Nas {
    pub fn dir(&self) -> &Path {
        &self.mounted
    }

    /// Leaves the empty directory that a share leaves which is not mounted.
    pub fn unmount(&self) {
        std::fs::rename(&self.mounted, &self.away).expect("unmount");
        std::fs::create_dir(&self.mounted).expect("the mount point");
    }

    /// Makes the share answer again, and waits until that is known. Nothing may have been written meanwhile.
    pub async fn mount(&self) {
        std::fs::remove_dir(&self.mounted).expect("an empty mount point");
        std::fs::rename(&self.away, &self.mounted).expect("mount");
        until(|| self.reach.is_here()).await;
    }

    /// Whoever looks for the marker gets no answer from now on, until [`answer`](Self::answer).
    pub fn hang(&self) {
        let marker = self.mounted.join(MARKER);
        std::fs::rename(&marker, &self.away).expect("the marker");
        rustix::fs::mkfifoat(rustix::fs::CWD, &marker, rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR)
            .expect("a pipe");
    }

    pub async fn answer(&self) {
        let marker = self.mounted.join(MARKER);
        let pipe = marker.with_extension("pipe");
        std::fs::rename(&marker, &pipe).expect("the pipe");
        std::fs::rename(&self.away, &marker).expect("the marker");
        // Whoever waits for a writer reads that there is nothing, and looks again.
        drop(std::fs::OpenOptions::new().read(true).write(true).open(&pipe).expect("the pipe"));
        until(|| self.reach.is_here()).await;
        std::fs::remove_file(pipe).expect("the pipe");
    }
}

/// Waits until `done`, which takes no longer than a busy machine needs.
pub async fn until(mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(30), "it never came to that");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A server with an empty database in a temporary directory.
pub struct TestApp {
    _dir: TempDir,
    state: AppState,
    router: Router,
}

impl TestApp {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// A server whose originals are in a directory of their own, watched at `pace`.
    pub fn with_nas(pace: Pace) -> (Self, Nas) {
        let to_nas = |config: &mut Config| {
            let nas = config.data_dir.with_file_name("nas");
            std::fs::create_dir(&nas).expect("the directory of the originals");
            config.originals_dir = Some(nas);
        };
        let app =
            Self::build_at(pace, to_nas, &search::TINY, &faces::TINY, &text::TINY, NonZeroUsize::MIN, |state| state);
        let mounted = app.state.config().originals_dir.clone().expect("a directory of their own");
        let nas = Nas { away: mounted.with_file_name("away"), mounted, reach: app.state.storage().reach().clone() };
        (app, nas)
    }

    /// A server whose configuration `configure` adjusted.
    pub fn with(configure: impl FnOnce(&mut Config)) -> Self {
        Self::build(configure, &search::TINY, &faces::TINY, &text::TINY, NonZeroUsize::MIN, |state| state)
    }

    /// A server whose search runs `model` with up to `threads` threads.
    pub fn with_model(model: &'static ModelSet, threads: NonZeroUsize) -> Self {
        Self::build(|_| {}, model, &faces::TINY, &text::TINY, threads, |state| state)
    }

    /// A server that finds faces with `set` and up to `threads` threads.
    pub fn with_faces(set: &'static FaceSet, threads: NonZeroUsize) -> Self {
        Self::build(|_| {}, &search::TINY, set, &text::TINY, threads, |state| state)
    }

    /// A server that reads text with `set` and up to `threads` threads.
    pub fn with_texts(set: &'static TextSet, threads: NonZeroUsize) -> Self {
        Self::build(|_| {}, &search::TINY, &faces::TINY, set, threads, |state| state)
    }

    /// A server with both directories on a volume of 1000 GiB of which `free` tells how many bytes are left.
    pub fn with_free_space(free: Arc<AtomicU64>) -> Self {
        Self::build(
            |_| {},
            &search::TINY,
            &faces::TINY,
            &text::TINY,
            NonZeroUsize::MIN,
            |state| state.with_room(move |_| Ok(Room { total: VOLUME, free: free.load(Ordering::SeqCst) })),
        )
    }

    /// A server that fetches map tiles from `upstream` and keeps at most `cap` bytes of them.
    pub fn with_tile_server(upstream: &str, cap: u64) -> Self {
        Self::build(
            |_| {},
            &search::TINY,
            &faces::TINY,
            &text::TINY,
            NonZeroUsize::MIN,
            |state| state.with_tile_server(format!("{upstream}/"), cap),
        )
    }

    /// A server that takes the media tools to be confined, or not, whatever this machine can do. They do not work.
    pub fn with_confined_tools(confined: bool) -> Self {
        // `elea-confine --check` prints what is missing.
        let helper = if confined { "true" } else { "echo" };
        let nowhere = Workplaces { copies: PathBuf::new(), drafts: PathBuf::new() };
        let media = media_with(Confine::new(helper.into()).expect("a program every system has"), nowhere);
        Self::build(
            |_| {},
            &search::TINY,
            &faces::TINY,
            &text::TINY,
            NonZeroUsize::MIN,
            |state| state.with_media(media),
        )
    }

    /// A server without `elea-ml` to read QR codes with.
    pub fn without_code_reader() -> Self {
        Self::build(
            |_| {},
            &search::TINY,
            &faces::TINY,
            &text::TINY,
            NonZeroUsize::MIN,
            |state| {
                let (confine, reachable) = (media().confine().clone(), state.config().derived_dir.clone());
                state.with_codes(CodeReader::new(reachable.join("no-elea-ml"), confine, reachable))
            },
        )
    }

    fn build(
        configure: impl FnOnce(&mut Config),
        model: &'static ModelSet,
        face_set: &'static FaceSet,
        text_set: &'static TextSet,
        threads: NonZeroUsize,
        adjust: impl FnOnce(AppState) -> AppState,
    ) -> Self {
        Self::build_at(UNNOTICED, configure, model, face_set, text_set, threads, adjust)
    }

    fn build_at(
        pace: Pace,
        configure: impl FnOnce(&mut Config),
        model: &'static ModelSet,
        face_set: &'static FaceSet,
        text_set: &'static TextSet,
        threads: NonZeroUsize,
        adjust: impl FnOnce(AppState) -> AppState,
    ) -> Self {
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut config = Config {
            addr: ([127, 0, 0, 1], 0).into(),
            data_dir: dir.path().join("data"),
            originals_dir: None,
            derived_dir: dir.path().join("derived"),
            web_dir: None,
            import_dir: None,
            public_url: None,
            secret_key_file: dir.path().join("data/secret.key"),
            max_upload_bytes: 1024 * 1024 * 1024,
            nightly_at: jiff::civil::Time::constant(3, 0, 0, 0),
            trusted_proxies: TrustedProxies::default(),
            // Nothing listens there: a test that needs the model puts it in place.
            models_url: Some("http://127.0.0.1:9/models/".parse().expect("a URL")),
        };
        configure(&mut config);
        config.prepare().expect("a valid configuration");
        let storage = originals::open_at(&config, pace).expect("open the storage");
        let store = Store::open(&config.database_path()).expect("open the store");
        let derived = Derived::open(&config.derived_dir).expect("open the derived files");
        // Tests count what is left of uploads in the directory of the storage.
        let media = media_in(Workplaces { copies: std::env::temp_dir(), drafts: derived.tmp_dir() });
        let (confine, reachable) = (media.confine(), &config.derived_dir);
        let codes = CodeReader::new(elea_ml(), confine.clone(), reachable.clone());
        let ml = Worker::new(elea_ml(), threads, confine.clone(), reachable.clone(), Share::default());
        let search = Search::new(model, config.models_url.clone(), derived.models_dir(), ml.clone());
        let faces = Faces::new(face_set, config.models_url.clone(), derived.models_dir(), ml.clone());
        let texts = TextReader::new(text_set, config.models_url.clone(), derived.models_dir(), ml.clone());
        let subjects = Subjects::new(
            [&subjects::TINY, &subjects::TINY_SKY],
            config.models_url.as_ref(),
            &derived.models_dir(),
            ml,
        );
        let passwords = password::cheap();
        let state = AppState::new(
            "1.2.3", config, store, storage, derived, media, passwords, search, faces, texts, subjects, codes,
        );
        // Whether the tests pass must not depend on how full the disk below them is.
        let state = adjust(state.with_room(|_| Ok(Room { total: VOLUME, free: VOLUME })));
        let router = router(state.clone());
        Self { _dir: dir, state, router }
    }

    pub fn store(&self) -> &Store {
        self.state.store()
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// Puts the tiny model of `crates/ml/testdata` in place, as a finished download would.
    pub fn install_models(&self) {
        let dir = self.state.derived().models_dir();
        std::fs::create_dir_all(&dir).expect("models directory");
        for name in ["visual.onnx", "textual.onnx", "tokenizer.json"] {
            std::fs::copy(test_model(name), dir.join(name)).expect("model file");
        }
        self.state.search().models().check().expect("check the models");
    }

    /// Turns faces on with the tiny models of `crates/ml/testdata` in place.
    pub async fn turn_faces_on(&self) {
        let dir = self.state.derived().models_dir();
        std::fs::create_dir_all(&dir).expect("models directory");
        for name in ["detector.onnx", "recogniser.onnx"] {
            std::fs::copy(test_model(name), dir.join(name)).expect("model file");
        }
        self.state.faces().models().check().expect("check the models");
        self.sql("UPDATE settings SET faces_enabled = 1", []).await;
    }

    /// Puts the tiny text models of `crates/ml/testdata` in place.
    pub fn install_text_models(&self) {
        let dir = self.state.derived().models_dir();
        std::fs::create_dir_all(&dir).expect("models directory");
        for name in ["text-detector.onnx", "text-recogniser.onnx", "text-characters.yml"] {
            std::fs::copy(test_model(name), dir.join(name)).expect("model file");
        }
        self.state.texts().models().check().expect("check the models");
    }

    /// Turns finding subjects on with the tiny model of `crates/ml/testdata` in place.
    pub async fn turn_subjects_on(&self) {
        let dir = self.state.derived().models_dir();
        std::fs::create_dir_all(&dir).expect("models directory");
        std::fs::copy(test_model("subject.onnx"), dir.join("subject.onnx")).expect("model file");
        self.state.subjects().finder(SubjectKind::Subject).check().expect("check the model");
        self.sql("UPDATE settings SET subjects_enabled = 1", []).await;
    }

    /// The same for the sky, beside which the subject is found as before.
    pub async fn turn_sky_on(&self) {
        self.turn_subjects_on().await;
        let dir = self.state.derived().models_dir();
        for name in ["sky-finder.onnx", "sky-drawer.onnx"] {
            std::fs::copy(test_model(name), dir.join(name)).expect("model file");
        }
        self.state.subjects().finder(SubjectKind::Sky).check().expect("check the models");
    }

    /// Puts the real files of `package` in place from the directory `variable` names. A link would lead `elea-ml` to
    /// where it may not read.
    pub fn copy_models(&self, variable: &str, package: &Package) {
        let (from, dir) = (measured_dir(variable), self.state.derived().models_dir());
        std::fs::create_dir_all(&dir).expect("models directory");
        for name in package.files.iter().map(|spec| spec.name) {
            std::fs::copy(from.join(name), dir.join(name)).expect("model file");
        }
    }

    /// Sends a request; it comes from 127.0.0.1 unless it carries its own `ConnectInfo`.
    pub async fn send(&self, request: Request<Body>) -> TestResponse {
        let response = self.open(request).await;
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.expect("body").to_bytes();
        TestResponse { status, headers, body }
    }

    /// Sends a request like [`TestApp::send`] and leaves the body unread, for responses that stream.
    pub async fn open(&self, mut request: Request<Body>) -> Response<Body> {
        if request.extensions().get::<ConnectInfo<SocketAddr>>().is_none() {
            request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        }
        self.router.clone().oneshot(request).await.expect("the router is infallible")
    }

    /// A new invitation's token.
    pub async fn invite(&self, is_admin: bool) -> String {
        let invitation = accounts::issue_invitation(self.store(), is_admin, None, accounts::DEFAULT_INVITATION_HOURS)
            .await
            .expect("issue an invitation");
        invitation.token.as_str().to_owned()
    }

    /// Accepts a new invitation as `username` with [`PASSWORD`] and returns the user's session.
    pub async fn sign_up(&self, username: &str, is_admin: bool) -> Session {
        let token = self.invite(is_admin).await;
        let response = self
            .send(
                request(Method::POST, &format!("/api/invitations/{token}/accept"))
                    .json(&json!({ "username": username, "name": username, "password": PASSWORD })),
            )
            .await;
        assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
        let id = response.json()["id"].as_str().expect("an id").to_owned();
        Session { id, cookie: response.session_cookie().expect("a session cookie") }
    }

    /// Signs in to the web app and returns the response.
    pub async fn sign_in(&self, username: &str, password: &str) -> TestResponse {
        self.send(
            request(Method::POST, "/api/auth/session").json(&json!({ "username": username, "password": password })),
        )
        .await
    }

    /// Signs in an app install for `username` with [`PASSWORD`] and returns its id and token.
    pub async fn device(&self, username: &str) -> (String, String) {
        let response = self
            .send(request(Method::POST, "/api/auth/device").json(&json!({
                "username": username,
                "password": PASSWORD,
                "deviceName": " Anna's iPhone ",
                "platform": "ios",
            })))
            .await;
        assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
        let body = response.json();
        (body["deviceId"].as_str().expect("id").to_owned(), body["token"].as_str().expect("token").to_owned())
    }

    /// Uploads the file at `path` in `role` as one of `session`'s and returns its asset.
    pub async fn upload(&self, session: &Session, role: &str, path: &Path) -> Uuid {
        let bytes = std::fs::read(path).expect("file to upload");
        let length = bytes.len().to_string();
        let response = self
            .send(
                request(Method::POST, "/api/uploads")
                    .session(session)
                    .header("Elea-Resource-Role", role)
                    .header(header::CONTENT_LENGTH, length)
                    .body("application/octet-stream", bytes),
            )
            .await;
        assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
        response.json()["assetId"].as_str().expect("asset id").parse().expect("id")
    }

    /// Uploads the file at `path` in `role` from the app with `token`, as the asset with `local_id` on the device,
    /// and returns its asset.
    pub async fn upload_from_app(&self, token: &str, role: &str, local_id: &str, path: &Path) -> Uuid {
        let bytes = std::fs::read(path).expect("file to upload");
        let length = bytes.len().to_string();
        let response = self
            .send(
                request(Method::POST, "/api/uploads")
                    .bearer(token)
                    .header("Elea-Resource-Role", role)
                    .header("Elea-Local-Id", local_id)
                    .header(header::CONTENT_LENGTH, length)
                    .body("application/octet-stream", bytes),
            )
            .await;
        assert!(response.status.is_success(), "{:?}", response.body);
        response.json()["assetId"].as_str().expect("asset id").parse().expect("id")
    }

    /// Uploads a Live Photo from the app with `token`, a photo and its motion video, and returns its asset.
    pub async fn live_photo(&self, token: &str) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        self.live_photo_with(token, &fixtures::video(dir.path(), "a.mov")).await
    }

    /// The same with this motion video.
    pub async fn live_photo_with(&self, token: &str, video: &Path) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        let photo = self.upload_from_app(token, "photo", "L1/001", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        let video = self.upload_from_app(token, "pairedVideo", "L1/001", video).await;
        assert_eq!(photo, video);
        photo
    }

    /// Runs SQL against the database, for preparing states the API cannot reach quickly.
    pub async fn sql(&self, sql: &'static str, params: impl rusqlite::Params + Send + 'static) {
        self.store().write(move |tx| Ok::<_, Error>(tx.execute(sql, params)?)).await.expect("SQL");
    }

    /// The steps SQLite takes to run `sql`, whose parameters stay unbound.
    pub async fn query_plan(&self, sql: String) -> Vec<String> {
        self.store()
            .read(move |conn| {
                let mut statement = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
                Ok::<_, Error>(statement.raw_query().mapped(|row| row.get(3)).collect::<rusqlite::Result<_>>()?)
            })
            .await
            .expect("a query plan")
    }

    pub async fn query_text(&self, sql: &'static str) -> String {
        self.store().read(move |conn| Ok::<_, Error>(conn.query_row(sql, [], |row| row.get(0))?)).await.expect("SQL")
    }

    /// Adds a real file to `user`'s library as an upload would.
    pub async fn ingest(&self, user: &str, file: &std::path::Path, role: ResourceRole, filename: &str) -> Uuid {
        let bytes = std::fs::read(file).expect("fixture");
        let staged = self.state.storage().stage(bytes.as_slice(), u64::MAX).await.expect("stage");
        let uploader = Uploader { user: user.parse().expect("a user id"), device: None };
        let facts = ClientFacts {
            role,
            original_filename: Some(filename.to_owned()),
            created_at: None,
            device_local_id: None,
            cloud_id: None,
            immich: None,
            camera_photo: None,
            library: None,
        };
        ingest(&self.state, staged, uploader, facts, Priority::Upload).await.expect("ingest").asset
    }

    /// Puts an `.xmp` file beside a photo.
    pub async fn sidecar(&self, user: &str, photo: Uuid, xmp: &str) -> Ingested {
        let staged = self.state.storage().stage(xmp.as_bytes(), u64::MAX).await.expect("stage");
        let uploader = Uploader { user: user.parse().expect("a user id"), device: None };
        let facts = ClientFacts {
            role: ResourceRole::Sidecar,
            original_filename: Some("IMG_1.xmp".to_owned()),
            created_at: None,
            device_local_id: None,
            cloud_id: None,
            immich: None,
            camera_photo: None,
            library: None,
        };
        let added = ingest_into(&self.state, staged, uploader, facts, Some(photo), Priority::Upload, |_, _| Ok(()));
        added.await.expect("ingest")
    }

    pub async fn query_i64(&self, sql: &'static str, params: impl rusqlite::Params + Send + 'static) -> i64 {
        self.store()
            .read(move |conn| Ok::<_, Error>(conn.query_row(sql, params, |row| row.get(0))?))
            .await
            .expect("SQL")
    }

    /// The latest sequence number the user's event streams announce.
    pub async fn latest(&self, session: &Session) -> i64 {
        let user = session.id.parse().expect("a user id");
        self.store()
            .read(move |conn| Ok::<_, Error>(crate::db::sync::latest(conn, user)?.anything))
            .await
            .expect("latest")
    }
}

/// A signed-in user: their id and the `Cookie` header value of their session.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub cookie: String,
}

/// Everything the tests of this process log.
#[derive(Clone, Default)]
pub struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Installs the process-wide subscriber once. A subscriber for one thread does not do: tracing decides whether a log
/// statement is wanted on the thread that reaches it first, which may be another test's.
pub fn captured() -> &'static Captured {
    static CAPTURED: OnceLock<Captured> = OnceLock::new();
    CAPTURED.get_or_init(|| {
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();
        tracing::subscriber::set_global_default(subscriber).expect("no other global subscriber");
        tracing::callsite::rebuild_interest_cache();
        captured
    })
}

pub fn request(method: Method, uri: &str) -> TestRequest {
    TestRequest(Request::builder().method(method).uri(uri))
}

pub struct TestRequest(request::Builder);

impl TestRequest {
    pub fn header(self, name: impl AsRef<str>, value: impl AsRef<str>) -> Self {
        Self(self.0.header(name.as_ref(), value.as_ref()))
    }

    pub fn bearer(self, token: &str) -> Self {
        self.header(header::AUTHORIZATION, format!("Bearer {token}"))
    }

    /// Sends the session cookie, as a browser on the server's own page does.
    pub fn session(self, session: &Session) -> Self {
        self.header(header::COOKIE, &session.cookie)
            .header(header::ORIGIN, "http://localhost")
            .header(header::HOST, "localhost")
    }

    /// Makes the request come from `address`.
    pub fn from(self, address: [u8; 4]) -> Self {
        Self(self.0.extension(ConnectInfo(SocketAddr::from((address, 40000)))))
    }

    pub fn empty(self) -> Request<Body> {
        self.0.body(Body::empty()).expect("valid request")
    }

    pub fn json(self, value: &Value) -> Request<Body> {
        self.body("application/json", value.to_string())
    }

    pub fn body(self, content_type: &str, body: impl Into<Body>) -> Request<Body> {
        self.0.header(header::CONTENT_TYPE, content_type).body(body.into()).expect("valid request")
    }
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl TestResponse {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    /// The `error` code of an error body.
    pub fn error(&self) -> String {
        self.json()["error"].as_str().expect("an error body").to_owned()
    }

    /// The `Set-Cookie` header of the session cookie.
    pub fn set_cookie(&self) -> Option<&str> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with(&format!("{SESSION_COOKIE}=")))
    }

    /// The `Cookie` header value that sends the session cookie this response set.
    pub fn session_cookie(&self) -> Option<String> {
        self.set_cookie().and_then(|value| value.split(';').next()).map(str::to_owned)
    }
}

#[path = "../../media/tests/dng/mod.rs"]
mod dng;
#[path = "../../media/tests/scene/mod.rs"]
mod scene;

/// Media files made by the media tools for tests; the tools must be installed.
pub mod fixtures {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::LazyLock;

    use rxing::Writer;

    fn tool<S: AsRef<OsStr>>(program: &str, args: impl IntoIterator<Item = S>) {
        let output = Command::new(program).args(args).output().unwrap_or_else(|error| {
            panic!("{program} could not run ({error}); the tests need exiftool, ffmpeg and vips")
        });
        assert!(output.status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr));
    }

    /// An `.xmp` file as programs for sorting photos write it, with `properties` as the XML of the description.
    pub fn xmp(properties: &str) -> String {
        format!(
            r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/">
{properties}
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#
        )
    }

    /// A test picture; the extension picks the format. `seed` varies the pixels, so pictures differ in content.
    pub fn picture(dir: &Path, name: &str, seed: u32) -> PathBuf {
        let path = dir.join(name);
        let source = format!("testsrc2=size=320x240,hue=h={seed}");
        let args = ["-v", "error", "-y", "-f", "lavfi", "-i", &source, "-frames:v", "1", "-update", "1"];
        tool("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
        path
    }

    /// A test picture in Display P3 that has its profile.
    pub fn wide(dir: &Path, name: &str) -> PathBuf {
        let (source, path) = (picture(dir, "source.png", 0), dir.join(name));
        let args = [OsStr::new("icc_transform"), source.as_os_str(), path.as_os_str(), OsStr::new("p3")];
        tool("vips", args.into_iter().chain([OsStr::new("--input-profile=srgb")]));
        path
    }

    /// A picture of one colour, named as ffmpeg knows it, such as `red`; the extension picks the format.
    pub fn colour(dir: &Path, name: &str, colour: &str) -> PathBuf {
        let path = dir.join(name);
        let source = format!("color=c={colour}:size=320x240");
        let args = ["-v", "error", "-y", "-f", "lavfi", "-i", &source, "-frames:v", "1", "-update", "1"];
        tool("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
        path
    }

    /// A picture the tiny face models find a face in for each of `colours`, a bright one as ffmpeg knows it, from left
    /// to right. Faces of one colour are the same person's; red and orange are alike, yellow and lime are others.
    /// `seed` varies the picture's width.
    pub fn faces(dir: &Path, name: &str, colours: &[&str], seed: u32) -> PathBuf {
        let path = dir.join(name);
        let mut source = format!("color=c=black:size={}x240", 480 + 2 * seed);
        for (x, colour) in (32..).step_by(128).zip(colours) {
            source.extend([",drawbox=y=64:w=64:h=64:t=fill:x=", &x.to_string(), ":color=", colour]);
        }
        let args = ["-v", "error", "-y", "-f", "lavfi", "-i", &source, "-frames:v", "1", "-update", "1", "-q:v", "1"];
        tool("ffmpeg", args.iter().map(OsStr::new).chain([path.as_os_str()]));
        path
    }

    /// A picture of 640 x 480 pixels with each of `texts` at its place from the left and the top, in the script of the
    /// tiny text models: the letters `ELANRTOÜ`, `129`, a comma and spaces. Other characters fail. `seed` makes files
    /// with the same text differ.
    pub fn page(dir: &Path, name: &str, seed: u32, texts: &[((u32, u32), &str)]) -> PathBuf {
        let mut picture = image::RgbImage::new(640, 480);
        for (x, y) in (0..256 * 8).map(|index| (index % 256, index / 256)) {
            if seed >> (x / 8) & 1 == 1 {
                picture.put_pixel(x, 472 + y, image::Rgb([48; 3]));
            }
        }
        for &((left, top), text) in texts {
            let width = 40 * u32::try_from(text.chars().count()).expect("short") + 16;
            for (x, y) in (0..width * 20).map(|index| (index % width, index / width)) {
                picture.put_pixel(left + x, top + y, image::Rgb([255; 3]));
            }
            for (at, character) in (0..).zip(text.chars()) {
                let rgb = match character {
                    'E' => [255, 0, 0],
                    'L' => [0, 255, 0],
                    'A' => [0, 0, 255],
                    'N' => [255, 255, 0],
                    'R' => [0, 255, 255],
                    'T' => [255, 0, 255],
                    'O' => [255, 128, 0],
                    'Ü' => [255, 0, 128],
                    '1' => [128, 255, 0],
                    '2' => [0, 255, 128],
                    '9' => [128, 0, 255],
                    ',' => [0, 128, 255],
                    ' ' => [128; 3],
                    other => panic!("{other} is not in the script"),
                };
                for (x, y) in (0..24 * 10).map(|index| (index % 24, index / 24)) {
                    picture.put_pixel(left + 16 + 40 * at + x, top + y, image::Rgb(rgb));
                }
            }
        }
        let path = dir.join(name);
        picture.save(&path).expect("saved");
        path
    }

    /// A white picture of 640 x 480 pixels with a QR code of each of `texts`, 240 pixels wide with its quiet zone, side
    /// by side from the upper left on.
    pub fn codes(dir: &Path, name: &str, texts: &[&str]) -> PathBuf {
        let mut picture = image::RgbImage::from_pixel(640, 480, image::Rgb([255; 3]));
        for (left, text) in (0..).step_by(320).zip(texts) {
            let code = rxing::qrcode::QRCodeWriter
                .encode(text, &rxing::BarcodeFormat::QR_CODE, 240, 240)
                .expect("a text that fits");
            for (x, y) in (0..240 * 240).map(|index| (index % 240, index / 240)).filter(|&(x, y)| code.get(x, y)) {
                picture.put_pixel(left + x, y, image::Rgb([0; 3]));
            }
        }
        let path = dir.join(name);
        picture.save(&path).expect("saved");
        path
    }

    /// A DNG with the camera and capture time given as exiftool tags, which pairs with a JPEG tagged the same.
    pub fn raw(dir: &Path, name: &str, seed: u32, tags: &[&str]) -> PathBuf {
        let tiff = picture(dir, &format!("{name}.tif"), seed);
        let path = dir.join(name);
        std::fs::rename(&tiff, &path).expect("rename the TIFF");
        tag(&path, &[&["-DNGVersion=1.4.0.0"], tags].concat());
        path
    }

    /// A DNG without anything of the sensor but a preview to render it from.
    pub fn raw_with_preview(dir: &Path, name: &str, seed: u32) -> PathBuf {
        raw_around(dir, name, &picture(dir, &format!("{name}.jpg"), seed))
    }

    /// The same with this JPEG.
    pub fn raw_around(dir: &Path, name: &str, preview: &Path) -> PathBuf {
        let preview = std::fs::read(preview).expect("the preview");
        let path = dir.join(name);
        std::fs::write(&path, super::dng::dng(320, 240, 1, None, Some(&preview))).expect("written");
        path
    }

    /// A DNG of nothing but what its sensor saw.
    pub fn bare_raw(dir: &Path, name: &str) -> PathBuf {
        let sensor: Vec<u8> = (0..240).flat_map(|row: u8| [0, row].repeat(320)).collect();
        let path = dir.join(name);
        std::fs::write(&path, super::dng::dng(320, 240, 1, Some(&sensor), None)).expect("written");
        path
    }

    /// The same through a filter of four colours, which `elea-raw` does not develop.
    pub fn four_colored_raw(dir: &Path, name: &str) -> PathBuf {
        let values: Vec<u8> = (0..240).flat_map(|row: u8| [0, row].repeat(320)).collect();
        let sensor = super::dng::Sensor { filters: &[0, 1, 2, 3], ..super::dng::Sensor::bayer(&values) };
        let path = dir.join(name);
        std::fs::write(&path, super::dng::dng_of([320, 240], 1, Some(sensor), None)).expect("written");
        path
    }

    /// A DNG that its sensor saw dark and its small JPEG shows bright, both from black at the left on.
    pub fn flat_raw(dir: &Path, name: &str, seed: u32) -> PathBuf {
        let light = |across: u32, side: u32| f64::from(across) / f64::from(side);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
        let sensor: Vec<u8> = (0..320 * 240_u32)
            .flat_map(|index| ((light(index % 320, 320).powi(4) * 65535.0) as u16).to_le_bytes())
            .collect();
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
        let shown = image::GrayImage::from_fn(160, 120, |x, _| image::Luma([(light(x, 160) * 255.0) as u8]));
        let jpeg = dir.join(format!("{name}.jpg"));
        image::DynamicImage::from(shown).into_rgb8().save(&jpeg).expect("saved");
        let jpeg = std::fs::read(&jpeg).expect("the small JPEG");
        let path = dir.join(name);
        let raw = super::dng::dng(320, 240, 1, Some(&sensor), Some(&jpeg));
        // What follows is nothing to whoever reads it but makes it another file.
        std::fs::write(&path, [raw, seed.to_le_bytes().to_vec()].concat()).expect("written");
        path
    }

    /// A DNG of a bright square on dark, which is a subject to the tiny model however it is developed. Its small JPEG shows
    /// both brighter.
    pub fn square_raw(dir: &Path, name: &str) -> PathBuf {
        let is_square = |x: u32, y: u32| (64..192).contains(&x) && (48..192).contains(&y);
        let sensor: Vec<u8> = (0..320 * 240_u32)
            .map(|index| if is_square(index % 320, index / 320) { 40_000_u16 } else { 500 })
            .flat_map(u16::to_le_bytes)
            .collect();
        let shown =
            image::RgbImage::from_fn(160, 120, |x, y| image::Rgb([if is_square(x * 2, y * 2) { 250 } else { 40 }; 3]));
        let jpeg = dir.join(format!("{name}.jpg"));
        shown.save(&jpeg).expect("saved");
        let jpeg = std::fs::read(&jpeg).expect("the small JPEG");
        let path = dir.join(name);
        std::fs::write(&path, super::dng::dng(320, 240, 1, Some(&sensor), Some(&jpeg))).expect("written");
        path
    }

    /// The RAW of a scene with a burnt out sun and the JPEG that its camera made of it, tagged alike so that they are one
    /// photo. A phone makes one side of its picture brighter than the other.
    pub fn scene(dir: &Path, phone: bool, tags: &[&str]) -> [PathBuf; 2] {
        static SCENES: [LazyLock<[Vec<u8>; 2]>; 2] = [
            LazyLock::new(|| super::scene::photo(|_| 1.0)),
            LazyLock::new(|| super::scene::photo(|[x, _]| 1.0 + 0.8 / (1.0 + ((x - 580.0) / 20.0).exp()))),
        ];
        let [raw, pixels, jpeg] = ["scene.dng", "scene.ppm", "scene.jpg"].map(|name| dir.join(name));
        let [sensor, picture] = &*SCENES[usize::from(phone)];
        std::fs::write(&raw, sensor).expect("written");
        std::fs::write(&pixels, picture).expect("written");
        let quality = format!("{}[Q=95]", jpeg.display());
        tool("vips", [OsStr::new("copy"), pixels.as_os_str(), OsStr::new(&quality)]);
        for path in [&raw, &jpeg] {
            tag(path, tags);
        }
        [raw, jpeg]
    }

    /// A two-second video in H.264, which every client plays.
    pub fn video(dir: &Path, name: &str) -> PathBuf {
        encode(dir, name, &["-c:v", "libx264"])
    }

    /// The same in HEVC, which not every client plays.
    pub fn heavy_video(dir: &Path, name: &str) -> PathBuf {
        encode(dir, name, &["-c:v", "libx265", "-x265-params", "log-level=error"])
    }

    fn encode(dir: &Path, name: &str, codec: &[&str]) -> PathBuf {
        let path = dir.join(name);
        let source = ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30", "-t", "2"];
        let args = source.iter().chain(codec).chain(&["-pix_fmt", "yuv420p"]).map(OsStr::new);
        tool("ffmpeg", args.chain([path.as_os_str()]));
        path
    }

    /// A six-second video in H.264 with a tone, which is red, then green from 2 s on and blue from 4 s on, with a key frame
    /// every second. It says where and by what it was recorded; `seed` makes its file another one.
    pub fn colours(dir: &Path, name: &str, seed: u32) -> PathBuf {
        let path = dir.join(name);
        let source = "color=c=red:s=320x240:r=10,drawbox=c=lime:t=fill:enable='between(t,2,3.95)',\
            drawbox=c=blue:t=fill:enable='gte(t,3.95)'";
        let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", source];
        args.extend(["-f", "lavfi", "-i", "sine=frequency=440", "-t", "6", "-c:v", "libx264", "-g", "10"]);
        args.extend(["-pix_fmt", "yuv420p", "-c:a", "aac", "-movflags", "use_metadata_tags"]);
        args.extend(["-metadata", "location=+46.2000+006.1500/", "-metadata", "make=Secret"]);
        args.extend(["-metadata", "creation_time=2024-06-05T10:00:00Z", "-metadata"]);
        let comment = format!("comment={seed}");
        tool("ffmpeg", args.into_iter().map(OsStr::new).chain([OsStr::new(&comment), path.as_os_str()]));
        path
    }

    /// A motion photo as Google's cameras write it: a JPEG with an MP4 behind it, whose length the XMP names. Returns
    /// where the MP4 begins.
    pub fn motion_photo(dir: &Path, name: &str, seed: u32) -> (PathBuf, usize) {
        motion_photo_with(dir, name, seed, &video(dir, &format!("{name}.mp4")))
    }

    /// The same with this MP4.
    pub fn motion_photo_with(dir: &Path, name: &str, seed: u32, clip: &Path) -> (PathBuf, usize) {
        let clip = std::fs::read(clip).expect("clip");
        let path = picture(dir, name, seed);
        let items = format!(
            "[{{Item={{Mime=image/jpeg,Semantic=Primary}}}},{{Item={{Mime=video/mp4,Semantic=MotionPhoto,Length={}}}}}]",
            clip.len()
        );
        tag(&path, &["-XMP-GCamera:MotionPhoto=1", &format!("-XMP-GContainer:ContainerDirectory={items}")]);
        let mut photo = std::fs::read(&path).expect("photo");
        let offset = photo.len();
        photo.extend(clip);
        std::fs::write(&path, photo).expect("motion photo");
        (path, offset)
    }

    /// Writes metadata tags in exiftool's `-Tag=value` form.
    pub fn tag(path: &Path, tags: &[&str]) {
        let args = ["-q", "-overwrite_original"].iter().map(OsStr::new).chain(tags.iter().map(OsStr::new));
        tool("exiftool", args.chain([path.as_os_str()]));
    }
}
