use std::collections::HashMap;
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
    assert_eq!((app.engine.photo_count(), app.engine.unsent_changes()), (Ok(0), Ok(0)));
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
