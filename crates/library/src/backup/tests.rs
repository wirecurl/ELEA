use std::collections::HashMap;
use std::sync::mpsc::Receiver;

use elea_protocol::{AssetSelection, Command};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::record::Record;
use super::*;
use crate::Event;
use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, User, jpeg, open, paths, video};

const ALL: Wish = Wish { photos: true, videos: true, in_cloud: false, backlog: true };
const NONE: [&str; 0] = [];
const HOUR: i64 = 3_600_000;

/// A phone with its photo library, and what plays the system that sends files.
struct Phone {
    library: Library,
    files: HashMap<(String, ResourceRole), Vec<u8>>,
    http: reqwest::Client,
    _events: Receiver<Event>,
    _directory: TempDir,
}

impl Phone {
    fn new(server: &TestServer) -> Self {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open(&paths(&directory), &MemorySecrets::default());
        let phone = Self {
            library,
            files: HashMap::new(),
            http: reqwest::Client::new(),
            _events: events,
            _directory: directory,
        };
        phone.sign_in(server, server.admin());
        phone.backup().set_settings(BackupSettings { on: true, ..BackupSettings::default() }).expect("settings");
        phone
    }

    fn sign_in(&self, server: &TestServer, user: &User) {
        self.library.sign_in_elea(&server.url, &user.username, PASSWORD, "Phone").expect("sign in");
    }

    fn backup(&self) -> Backup {
        self.library.backup().expect("backup")
    }

    /// Puts an asset with these files into the photo library, or changes it.
    fn put(&mut self, id: &str, modified: i64, files: Vec<(ResourceRole, Vec<u8>)>) {
        let is_video = files.iter().any(|(role, _)| *role == ResourceRole::Video);
        self.backup().update(&[PhoneAsset { is_video, ..asset(id, modified) }], &[], b"seen").expect("update");
        self.files.extend(files.into_iter().map(|(role, bytes)| ((id.to_owned(), role), bytes)));
    }

    /// Names the files of the asset and reads those that are asked for.
    fn read(&self, id: &str) -> Vec<ReadFile> {
        let mut roles: Vec<_> = self.files.keys().filter(|(of, _)| of == id).map(|(_, role)| *role).collect();
        roles.sort_by_key(|role| role_name(*role));
        let files: Vec<_> = roles.into_iter().map(|role| PhoneFile { role, name: "Grün 1.JPG".to_owned() }).collect();
        let unread = self.backup().list(id, &files).expect("list");
        unread.into_iter().map(|role| self.file(id, role)).collect()
    }

    fn file(&self, id: &str, role: ResourceRole) -> ReadFile {
        let bytes = &self.files[&(id.to_owned(), role)];
        let sha256 = Sha256::digest(bytes).iter().fold(String::new(), |hex, byte| format!("{hex}{byte:02x}"));
        ReadFile { local_id: id.to_owned(), role, sha256, bytes: bytes.len() as u64 }
    }

    /// Reads the asset and returns what is to be sent of it.
    fn offer(&self, id: &str) -> Vec<Upload> {
        let verdicts = self.backup().offer(&self.read(id)).expect("offer");
        verdicts
            .into_iter()
            .filter_map(|verdict| match verdict {
                Verdict::Send(upload) => Some(upload),
                Verdict::Done => None,
                Verdict::Later => panic!("the server is there"),
            })
            .collect()
    }

    /// Sends a request as the system does, with at most `most` bytes of what it is to carry.
    fn send(&self, upload: &Upload, bytes: &[u8], most: usize) -> Answer {
        let [from, length] = [upload.offset, upload.length].map(|count| usize::try_from(count).expect("small"));
        let body = bytes[from..from + length.min(most)].to_vec();
        let method = upload.method.parse().expect("a method");
        let mut request = self.http.request(method, &upload.url).body(body);
        for (name, value) in &upload.headers {
            // What arrived of a request that broke off counts as a part.
            let is_cut = *name == "upload-complete" && length > most;
            request = request.header(*name, if is_cut { "?0" } else { value });
        }
        self.library.inner.runtime.block_on(async {
            let answer = request.send().await.expect("an answer");
            let status = answer.status().as_u16();
            Answer { status, retry_after: None, body: answer.bytes().await.expect("body").to_vec() }
        })
    }

    /// Has everything of the asset sent.
    fn back_up(&self, id: &str, role: ResourceRole) {
        let [upload] = &self.offer(id)[..] else { panic!("one file is to be sent") };
        let answer = self.send(upload, &self.files[&(id.to_owned(), role)], usize::MAX);
        assert_eq!(self.backup().answered(&upload.id, Some(&answer)).expect("answered"), None);
    }

    fn next(&self) -> Vec<String> {
        next(&self.backup(), ALL)
    }
}

fn next(backup: &Backup, wish: Wish) -> Vec<String> {
    backup.next(wish, 10).expect("next").into_iter().map(|asset| asset.local_id).collect()
}

fn asset(id: &str, modified: i64) -> PhoneAsset {
    PhoneAsset { local_id: id.to_owned(), is_video: false, is_screenshot: false, created: 1_700_000_000_000, modified }
}

fn refused(status: u16, code: &str) -> Answer {
    let body = if code.is_empty() { Vec::new() } else { json!({ "error": code, "message": "" }).to_string().into() };
    Answer { status, retry_after: None, body }
}

/// A photo of so many bytes, which is a small one with zeros behind it.
fn padded(seed: u8, bytes: usize) -> Vec<u8> {
    let mut photo = jpeg(seed);
    photo.resize(bytes, 0);
    photo
}

fn library_of(server: &TestServer) -> Vec<Value> {
    let page = server.call(server.admin(), reqwest::Method::GET, "sync", None);
    page["assets"].as_array().expect("assets").clone()
}

fn device(server: &TestServer) -> Value {
    let devices = server.call(server.admin(), reqwest::Method::GET, "devices", None);
    devices.as_array().expect("devices")[0].clone()
}

#[test]
fn a_photo_goes_up_once_and_its_edit_after_it() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    phone.put("a/L0/001", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    assert_eq!(phone.next(), ["a/L0/001"]);

    let [upload] = &phone.offer("a/L0/001")[..] else { panic!("one file is to be sent") };
    assert_eq!((upload.method, upload.offset, upload.length), ("POST", 0, jpeg(1).len() as u64));
    assert!(!format!("{upload:?}").contains("Bearer"), "the token shows");
    assert_eq!(phone.next(), NONE, "it is on its way");
    assert_eq!(phone.backup().status().expect("status").photos_left, 1);

    let answer = phone.send(upload, &jpeg(1), usize::MAX);
    assert_eq!(phone.backup().answered(&upload.id, Some(&answer)).expect("answered"), None);
    let status = phone.backup().status().expect("status");
    assert_eq!((status.photos_left, status.photos_backed_up, status.failed), (0, 1, 0));
    assert!(status.succeeded.is_some());
    assert_eq!(phone.next(), NONE);

    // Taken in again as it was, such as after a full look at the photo library.
    phone.backup().replace(&[asset("a/L0/001", 1)], b"later").expect("replace");
    assert_eq!(phone.backup().seen().expect("seen").as_deref(), Some(&b"later"[..]));
    assert_eq!(phone.next(), NONE);

    phone.put("a/L0/001", 2, vec![(ResourceRole::FullSizePhoto, jpeg(2))]);
    assert_eq!(phone.next(), ["a/L0/001"]);
    let read = phone.read("a/L0/001");
    assert_eq!(read.iter().map(|file| file.role).collect::<Vec<_>>(), [ResourceRole::FullSizePhoto], "only the edit");
    phone.back_up("a/L0/001", ResourceRole::FullSizePhoto);
    assert_eq!(phone.next(), NONE);

    // Only its date changed: the edit is read, but it is there already.
    phone.backup().update(&[asset("a/L0/001", 3)], &[], b"seen").expect("update");
    assert_eq!(phone.offer("a/L0/001"), []);
    assert_eq!(phone.next(), NONE);

    let there = library_of(&server);
    assert_eq!(there.len(), 1, "both files are of one asset");
    let detail = server.call(
        server.admin(),
        reqwest::Method::GET,
        &format!("assets/{}", there[0]["id"].as_str().expect("id")),
        None,
    );
    assert!(detail.to_string().contains("Grün 1.JPG"), "{detail}");
}

#[test]
fn what_the_server_has_already_is_not_sent() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    server.upload(server.admin(), 1);
    phone.put("a", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    phone.put("b", 1, vec![(ResourceRole::Photo, jpeg(1)), (ResourceRole::PairedVideo, video(1))]);
    assert_eq!(phone.offer("a"), []);
    let sent = phone.offer("b");
    assert_eq!(sent.len(), 1, "only the video");
    let status = phone.backup().status().expect("status");
    assert_eq!((status.photos_left, status.photos_backed_up), (1, 1), "a Live Photo needs both");
    assert_eq!(phone.backup().offer(&[]).expect("nothing"), []);
}

#[test]
fn what_went_up_while_the_app_was_closed_is_not_read() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    let (photo, motion) = (jpeg(1), video(1));
    phone.put("a", 1, vec![(ResourceRole::Photo, photo.clone()), (ResourceRole::PairedVideo, motion)]);
    let access = phone.backup().access();
    let sent = phone.library.inner.runtime.block_on(async {
        let request = phone.http.post(&access.uploads).header("authorization", &access.authorization);
        let request = request.header("elea-resource-role", "photo").header("elea-local-id", "a");
        request.body(photo).send().await.expect("an answer").status()
    });
    assert_eq!(sent, 201);

    assert_eq!(phone.read("a").len(), 2);
    phone.backup().recognise(&["a".to_owned(), "gone".to_owned()]).expect("recognise");
    let [motion] = &phone.read("a")[..] else { panic!("the video is still to go up") };
    assert_eq!(motion.role, ResourceRole::PairedVideo);
    phone.back_up("a", ResourceRole::PairedVideo);
    assert_eq!(phone.next(), NONE);
    let [asset] = &library_of(&server)[..] else { panic!("one asset") };
    assert_eq!(asset["resources"].as_array().map(Vec::len), Some(2));

    // An edit says nothing about the original, and may be another one by now.
    phone.put("a", 2, vec![(ResourceRole::FullSizePhoto, jpeg(3))]);
    phone.read("a");
    phone.backup().recognise(&["a".to_owned()]).expect("recognise");
    assert_eq!(phone.read("a").iter().map(|file| file.role).collect::<Vec<_>>(), [ResourceRole::FullSizePhoto]);
}

#[test]
fn a_large_file_goes_on_where_it_was() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    let bytes = padded(1, 70 << 20);
    phone.put("a", 1, vec![(ResourceRole::Photo, bytes.clone())]);
    let [first] = &phone.offer("a")[..] else { panic!("one file is to be sent") };
    assert_eq!((first.method, first.offset, first.length), ("PATCH", 0, 70 << 20));

    phone.send(first, &bytes, 5 << 20);
    let second = phone.backup().answered(&first.id, None).expect("answered").expect("it goes on");
    assert_eq!((second.offset, second.length), (5 << 20, 65 << 20));

    // Something before the server takes no more than so much at once.
    let third = phone.backup().answered(&second.id, Some(&refused(413, ""))).expect("answered").expect("in parts");
    assert_eq!((third.offset, third.length), (5 << 20, 32 << 20));
    let answer = phone.send(&third, &bytes, usize::MAX);
    let fourth = phone.backup().answered(&third.id, Some(&answer)).expect("answered").expect("the next part");
    assert_eq!((fourth.offset, fourth.length), (37 << 20, 32 << 20));

    // Nothing of it arrived, so it rests and goes on from there another time.
    assert_eq!(phone.backup().answered(&fourth.id, None).expect("answered"), None);
    assert_eq!(phone.next(), NONE, "it rests");
    assert!(phone.backup().status().expect("status").next_try.is_some());
    phone.backup().wake().expect("wake");
    assert_eq!(phone.next(), ["a"]);
    let [again] = &phone.offer("a")[..] else { panic!("one file is to be sent") };
    assert_eq!(again.offset, 37 << 20);

    let answer = phone.send(again, &bytes, usize::MAX);
    let last = phone.backup().answered(&again.id, Some(&answer)).expect("answered").expect("the last part");
    assert_eq!((last.offset, last.length), (69 << 20, 1 << 20));
    // The answer got lost: the server is asked for it once more.
    phone.send(&last, &bytes, usize::MAX);
    let empty = phone.backup().answered(&last.id, None).expect("answered").expect("the answer is asked for");
    assert_eq!((empty.offset, empty.length), (70 << 20, 0));
    let answer = phone.send(&empty, &bytes, usize::MAX);
    assert_eq!(phone.backup().answered(&empty.id, Some(&answer)).expect("answered"), None);
    assert_eq!(phone.backup().status().expect("status").photos_backed_up, 1);
}

#[test]
fn a_large_file_begins_anew_when_the_server_forgot_it() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    let bytes = padded(1, 33 << 20);
    phone.put("a", 1, vec![(ResourceRole::Photo, bytes)]);
    let [first] = &phone.offer("a")[..] else { panic!("one file is to be sent") };
    let token = &first.headers.iter().find(|(name, _)| *name == "authorization").expect("token").1;
    let cancel = phone.http.delete(&first.url).header("authorization", token).send();
    let cancelled = phone.library.inner.runtime.block_on(cancel).expect("cancel");
    assert_eq!(cancelled.status(), 204);
    let answer = refused(404, "upload_not_found");
    assert_eq!(phone.backup().answered(&first.id, Some(&answer)).expect("answered"), None);
    phone.backup().wake().expect("wake");
    let [second] = &phone.offer("a")[..] else { panic!("one file is to be sent") };
    assert_ne!(second.url, first.url);
}

#[test]
fn what_the_server_refuses_is_told_and_sent_again_only_when_asked() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    phone.put("a", 1, vec![(ResourceRole::Photo, b"no photo".to_vec())]);
    phone.back_up("a", ResourceRole::Photo);
    assert_eq!(phone.next(), NONE);
    let status = phone.backup().status().expect("status");
    assert_eq!((status.photos_left, status.photos_backed_up, status.failed, status.deleted), (0, 0, 1, 0));
    let failure = FailedFile {
        local_id: "a".to_owned(),
        role: ResourceRole::Photo,
        name: "Grün 1.JPG".to_owned(),
        reason: "unsupported_media".to_owned(),
    };
    assert_eq!(phone.backup().failures().expect("failures"), [failure]);
    phone.backup().report().expect("report");
    assert_eq!(device(&server)["backup"]["report"], json!({ "waiting": 0, "failed": 1, "leftOut": 0 }));

    phone.backup().retry(Some("b")).expect("retry");
    assert_eq!(phone.next(), NONE, "another one was asked for");
    phone.backup().retry(None).expect("retry");
    assert_eq!(phone.next(), ["a"]);
    assert_eq!(phone.backup().failures().expect("failures"), []);
    assert_eq!(phone.offer("a").len(), 1);
}

#[test]
fn what_was_deleted_for_good_stays_away_until_the_user_wants_it() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    phone.put("a", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    phone.back_up("a", ResourceRole::Photo);
    let id = library_of(&server)[0]["id"].as_str().expect("id").parse().expect("uuid");
    let selection = || AssetSelection { asset_ids: vec![id] };
    assert_eq!(server.command(server.admin(), Command::Trash(selection())), 200);
    assert_eq!(server.command(server.admin(), Command::DeletePermanently(selection())), 200);

    phone.put("b", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    assert_eq!(phone.offer("b"), []);
    let status = phone.backup().status().expect("status");
    assert_eq!((status.failed, status.deleted, status.photos_backed_up), (1, 1, 1));
    phone.backup().report().expect("report");
    assert_eq!(device(&server)["backup"]["report"], json!({ "waiting": 0, "failed": 0, "leftOut": 1 }));

    phone.backup().retry(Some("b")).expect("retry");
    phone.back_up("b", ResourceRole::Photo);
    assert_eq!(phone.backup().status().expect("status").photos_backed_up, 2);
}

#[test]
fn signing_in_anew_reads_nothing_again() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    phone.put("a", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    phone.back_up("a", ResourceRole::Photo);
    phone.put("b", 1, vec![(ResourceRole::Photo, jpeg(2))]);
    let [old] = &phone.offer("b")[..] else { panic!("one file is to be sent") };

    server.revoke_devices(server.admin());
    assert!(matches!(phone.backup().begin(), Err(Error::Elea(elea::Error::SignedOut))));
    assert!(phone.library.account().is_some_and(|account| account.expired));
    assert_eq!(phone.next(), NONE, "nobody is signed in");
    assert_eq!(phone.backup().status().expect("status").photos_backed_up, 1, "still told");

    phone.sign_in(&server, server.admin());
    assert!(phone.backup().settings().expect("settings").on);
    assert_eq!(phone.next(), ["b", "a"]);
    assert_eq!(phone.backup().keep_sending(&[old.id.clone(), "x".to_owned()]).expect("keep"), [old.id.as_str(), "x"]);
    let late = refused(401, "unauthenticated");
    assert_eq!(phone.backup().answered(&old.id, Some(&late)).expect("answered"), None);
    assert!(phone.library.account().is_some_and(|account| !account.expired), "that was the token of before");
    phone.backup().begin().expect("begin");
    assert_eq!(phone.next(), ["b"], "the server has the other one");
}

#[test]
fn the_backup_goes_with_the_account() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    phone.put("a", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    let [upload] = &phone.offer("a")[..] else { panic!("one file is to be sent") };
    let before = phone.backup();
    phone.library.sign_out().expect("sign out");
    assert!(matches!(phone.library.backup(), Err(Error::SignedOut)));
    before.update(&[asset("late", 1)], &[], b"seen").expect("a worker that has not noticed yet");

    let ben = server.add_user("ben");
    phone.sign_in(&server, &ben);
    let backup = phone.backup();
    assert_eq!(backup.settings().expect("settings"), BackupSettings::default());
    assert_eq!((backup.seen().expect("seen"), next(&backup, ALL)), (None, Vec::new()));
    assert_eq!(backup.answered(&upload.id, Some(&refused(415, "unsupported_media"))).expect("answered"), None);
    assert_eq!(backup.failures().expect("failures"), []);
}

#[test]
fn whoever_signs_in_over_an_expired_account_begins_without_a_backup() {
    let (server, another) = (TestServer::start(), TestServer::start());
    let ben = server.add_user("ben");
    for (there, user) in [(&server, &ben), (&another, another.admin())] {
        let mut phone = Phone::new(&server);
        phone.put("a", 1, vec![(ResourceRole::Photo, jpeg(1))]);
        server.revoke_devices(server.admin());
        assert!(matches!(phone.backup().begin(), Err(Error::Elea(elea::Error::SignedOut))));
        let before = phone.backup();

        phone.sign_in(there, user);
        let backup = phone.backup();
        assert_eq!(backup.settings().expect("settings"), BackupSettings::default());
        assert_eq!((backup.seen().expect("seen"), next(&backup, ALL)), (None, Vec::new()));
        assert!(backup.access().uploads.starts_with(&there.url) && before.access() != backup.access());
    }
}

#[test]
fn a_server_that_is_away_is_left_alone_for_longer_each_time() {
    let mut server = TestServer::start();
    let mut phone = Phone::new(&server);
    phone.put("a", 1, vec![(ResourceRole::Photo, jpeg(1))]);
    let read = phone.read("a");
    server.stop();
    let waits = [1, 5, 15, 60, 60].map(|minutes| {
        let before = now();
        assert!(phone.backup().offer(&read).is_err());
        assert_eq!(phone.next(), NONE, "the server is left alone");
        let retry = phone.backup().status().expect("status").away_until.expect("a time");
        (minutes * 60_000..minutes * 60_000 + 30_000).contains(&(retry - before))
    });
    assert_eq!(waits, [true; 5]);
    server.restart();
    phone.backup().wake().expect("wake");
    assert_eq!(phone.next(), ["a"]);
    phone.back_up("a", ResourceRole::Photo);
    let status = phone.backup().status().expect("status");
    assert_eq!((status.away_until, status.next_try), (None, None));
}

#[test]
fn trouble_on_the_way_costs_only_a_rest() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    let network_page = Answer { status: 200, retry_after: None, body: b"<html>Sign in to the Wi-Fi".to_vec() };
    let answers = [None, Some(network_page), Some(refused(502, "")), Some(refused(403, "")), Some(refused(408, ""))];
    for (seed, answer) in (1..).zip(&answers) {
        let id = format!("a{seed}");
        phone.put(&id, 1, vec![(ResourceRole::Photo, jpeg(seed))]);
        let [upload] = &phone.offer(&id)[..] else { panic!("one file is to be sent") };
        assert_eq!(phone.backup().answered(&upload.id, answer.as_ref()).expect("answered"), None);
        assert!(!phone.next().contains(&id), "{answer:?}: it rests");
        assert_eq!(phone.backup().failures().expect("failures"), [], "{answer:?}");
        phone.backup().wake().expect("wake");
        assert!(phone.next().contains(&id), "{answer:?}: it comes again");
    }

    // A full disk is no matter of this one file.
    phone.put("b", 1, vec![(ResourceRole::Photo, jpeg(100))]);
    let [upload] = &phone.offer("b")[..] else { panic!("one file is to be sent") };
    let full = Answer { retry_after: Some(7200), ..refused(507, "insufficient_storage") };
    phone.backup().answered(&upload.id, Some(&full)).expect("answered");
    assert_eq!(phone.next(), NONE);
    let retry = phone.backup().status().expect("status").away_until.expect("a time");
    assert!(retry - now() > 119 * 60_000, "the server said when");
}

#[test]
fn what_ios_lost_is_sent_again() {
    let server = TestServer::start();
    let mut phone = Phone::new(&server);
    for (seed, id) in (1..).zip(["a", "b"]) {
        phone.put(id, 1, vec![(ResourceRole::Photo, jpeg(seed))]);
    }
    let [a, _] = [phone.offer("a"), phone.offer("b")];
    assert_eq!(phone.next(), NONE);
    assert_eq!(phone.backup().keep_sending(&[a[0].id.clone()]).expect("keep"), NONE);
    assert_eq!(phone.next(), ["b"]);
}

#[test]
fn names_are_encoded_for_headers() {
    assert_eq!(percent_encoded("IMG_1-~.JPG"), "IMG_1-~.JPG");
    assert_eq!(percent_encoded("ü %\n"), "%C3%BC%20%25%0A");
}

fn record() -> (Record, TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let record = Record::open(&directory.path().join("backup.sqlite3")).expect("open");
    record.belong_to("me", Uuid::from_u128(1)).expect("belong");
    (record, directory)
}

fn next_of(record: &Record, settings: BackupSettings, wish: Wish, now: i64) -> Vec<String> {
    let assets = record.next(settings, wish, 10, now).expect("next");
    assets.into_iter().map(|asset| asset.local_id).collect()
}

#[test]
fn new_arrivals_go_first_and_the_wish_and_the_settings_choose() {
    let (record, _directory) = record();
    let settings = BackupSettings::default();
    let old = PhoneAsset { created: 5, ..asset("old", 1) };
    let older = PhoneAsset { created: 4, is_video: true, ..asset("older", 1) };
    let screenshot = PhoneAsset { created: 3, is_screenshot: true, ..asset("screenshot", 1) };
    record.replace(&[older, old, screenshot], b"1", 100).expect("replace");
    // Received from someone just now, though taken long ago.
    record.update(&[PhoneAsset { created: 1, ..asset("received", 1) }], &[], b"2", 200).expect("update");
    assert_eq!(next_of(&record, settings, ALL, 300), ["received", "old", "older", "screenshot"]);
    assert_eq!(record.next(settings, ALL, 1, 300).expect("next").len(), 1);

    let without = BackupSettings { screenshots: false, ..settings };
    assert_eq!(next_of(&record, without, ALL, 300), ["received", "old", "older"]);
    assert_eq!(record.counts(without).expect("counts").photos_left, 2);
    assert_eq!(next_of(&record, settings, Wish { photos: false, ..ALL }, 300), ["older"]);
    assert_eq!(next_of(&record, without, Wish { videos: false, ..ALL }, 300), ["received", "old"]);

    record.set_in_cloud("old", true).expect("cloud");
    assert_eq!(next_of(&record, without, ALL, 300), ["received", "older"]);
    assert_eq!(next_of(&record, without, Wish { in_cloud: true, ..ALL }, 300), ["received", "old", "older"]);
    assert_eq!(record.counts(without).expect("counts").in_cloud, 1);

    record.update(&[], &["received".to_owned()], b"3", 400).expect("update");
    record.gone("older").expect("gone");
    record.gone("unknown").expect("gone");
    assert_eq!(next_of(&record, without, Wish { in_cloud: true, ..ALL }, 500), ["old"]);
}

#[test]
fn many_at_once_are_a_backlog_and_what_comes_after_it_is_not() {
    let (record, _directory) = record();
    let settings = BackupSettings::default();
    let some =
        |from: usize, count: usize| -> Vec<_> { (from..from + count).map(|n| asset(&n.to_string(), 1)).collect() };
    let new = || {
        let waiting = record.next(settings, Wish { backlog: false, ..ALL }, 1000, 0).expect("next");
        assert!(waiting.iter().all(|asset| !asset.is_backlog));
        waiting.len()
    };
    record.replace(&some(0, 201), b"1", 0).expect("replace");
    assert_eq!(new(), 0);
    record.update(&some(201, 200), &[], b"2", 0).expect("update");
    assert_eq!(new(), 200);
    // The phone forgot since when, so all of it comes once more, with one that is new.
    record.replace(&some(0, 402), b"3", 0).expect("replace");
    assert_eq!(new(), 201);
    let all = record.next(settings, ALL, 1000, 0).expect("next");
    assert_eq!((all.len(), all.iter().filter(|asset| asset.is_backlog).count()), (402, 201));
}

#[test]
fn what_failed_rests_until_its_time_or_a_change() {
    let (record, _directory) = record();
    let settings = BackupSettings::default();
    record.replace(&[asset("a", 1), asset("b", 1)], b"1", 0).expect("replace");
    let until = |attempts: u32| 100 + i64::from(attempts) * 1000;
    record.defer("a", until).expect("defer");
    assert_eq!(next_of(&record, settings, ALL, 99), ["b"]);
    assert_eq!(record.next_due(settings, 99).expect("due"), Some(100));
    assert_eq!(next_of(&record, settings, ALL, 100).len(), 2);
    record.defer("a", until).expect("defer");
    assert_eq!(record.next_due(settings, 100).expect("due"), Some(1100), "the second time");
    record.update(&[asset("a", 2)], &[], b"2", 100).expect("update");
    assert_eq!(next_of(&record, settings, ALL, 100), ["a", "b"], "a change may be the cure");
    record.defer("a", until).expect("defer");
    assert_eq!(record.next_due(settings, 99).expect("due"), Some(100), "counted anew");
}

#[test]
fn an_edit_during_the_upload_is_not_lost() {
    let (record, _directory) = record();
    let settings = BackupSettings::default();
    let named = |role| PhoneFile { role, name: "a.jpg".to_owned() };
    let files = [named(ResourceRole::Photo), named(ResourceRole::FullSizePhoto)];
    let read = |role, sha256: &str| ReadFile { local_id: "a".to_owned(), role, sha256: sha256.to_owned(), bytes: 1 };
    record.replace(&[asset("a", 1)], b"1", 0).expect("replace");
    assert_eq!(record.list("a", &files).expect("list").len(), 2);
    let photo = record.read(&read(ResourceRole::Photo, "p")).expect("read").expect("listed");
    let edit = record.read(&read(ResourceRole::FullSizePhoto, "e1")).expect("read").expect("listed");

    record.update(&[asset("a", 2)], &[], b"2", 0).expect("update");
    record.uploaded(&photo, 0).expect("uploaded");
    record.uploaded(&edit, 0).expect("uploaded");
    assert_eq!(next_of(&record, settings, ALL, 0), ["a"]);
    assert_eq!(record.list("a", &files).expect("list"), [ResourceRole::FullSizePhoto]);
    let edit = record.read(&read(ResourceRole::FullSizePhoto, "e2")).expect("read").expect("listed");
    record.uploaded(&edit, 0).expect("uploaded");
    assert_eq!(next_of(&record, settings, ALL, 0), NONE);

    // The user took the edit back, so nothing is left to read.
    record.update(&[asset("a", 3)], &[], b"3", 0).expect("update");
    assert_eq!(record.list("a", &files[..1]).expect("list"), []);
    assert_eq!(next_of(&record, settings, ALL, 0), NONE);
    assert_eq!(record.read(&read(ResourceRole::FullSizePhoto, "e3")).expect("read"), None, "it is no file any more");
    assert_eq!(record.list("unknown", &files).expect("list"), []);
}

#[test]
fn deleted_files_are_due_again_once_the_server_forgot_them() {
    let (record, _directory) = record();
    let settings = BackupSettings::default();
    record.replace(&[asset("a", 1)], b"1", 0).expect("replace");
    let files = [PhoneFile { role: ResourceRole::Photo, name: "a.jpg".to_owned() }];
    record.list("a", &files).expect("list");
    let read = ReadFile { local_id: "a".to_owned(), role: ResourceRole::Photo, sha256: "p".to_owned(), bytes: 1 };
    let file = record.read(&read).expect("read").expect("listed");
    record.failed(file.key, DELETED).expect("failed");
    record.redo_deleted(None).expect("redo");
    assert_eq!(next_of(&record, settings, ALL, 0), NONE);
    record.redo_deleted(Some(7)).expect("redo");
    assert_eq!(next_of(&record, settings, ALL, 0), ["a"]);
    record.failed(file.key, DELETED).expect("failed");
    record.list("a", &files).expect("list");
    record.redo_deleted(Some(7)).expect("redo");
    assert_eq!(next_of(&record, settings, ALL, 0), NONE, "that was known");
}

#[test]
fn the_record_outlives_the_process_but_not_its_user() {
    let (record, directory) = record();
    let settings = BackupSettings { on: true, screenshots: false, ..BackupSettings::default() };
    record.set_settings(settings).expect("settings");
    record.set_pause(Pause { failures: 2, until: HOUR }).expect("pause");
    drop(record);
    let record = Record::open(&directory.path().join("backup.sqlite3")).expect("open again");
    record.belong_to("me", Uuid::from_u128(1)).expect("belong");
    assert_eq!(record.settings().expect("settings"), settings);
    assert_eq!(record.pause().expect("pause"), Pause { failures: 2, until: HOUR });
    record.belong_to("me", Uuid::from_u128(2)).expect("belong");
    assert_eq!(record.settings().expect("settings"), settings);
    assert_eq!(record.pause().expect("pause"), Pause::default(), "a new sign-in tries at once");
    record.belong_to("you", Uuid::from_u128(3)).expect("belong");
    assert_eq!(record.settings().expect("settings"), BackupSettings::default());
}
