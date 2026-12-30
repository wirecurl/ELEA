//! What guests sent, against a real server and, for what that does not do on demand, against one with given answers.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use elea_protocol::{AlbumSelection, Command, GuestFileFilter, GuestFileState, LinkAccess};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::server_tests::{DEVICE, holding_back, one_user, signed_in, walk};
use super::testing::{MemorySecrets, PASSWORD, TestServer, User, jpeg, open, paths, video, wait_until};
use crate::{
    AssetRow, Error, ErrorKind, Event, GuestDecision, GuestFile, GuestList, GuestSummary, ImageSize, Library, Scope,
    flags,
};

const WAITING: GuestFileFilter = GuestFileFilter::Waiting;
const REFUSED: GuestFileFilter = GuestFileFilter::Refused;

/// A library that nobody sent anything yet, with an album and the token of a link guests add to it through.
struct Host {
    library: Library,
    events: Receiver<Event>,
    server: TestServer,
    anna: User,
    album: Uuid,
    token: String,
    directory: tempfile::TempDir,
    _secrets: MemorySecrets,
}

impl Host {
    fn new() -> Self {
        let server = TestServer::start();
        let anna = server.admin().clone();
        let album = server.album(&anna, "Lake", &[]);
        let token = server.guest_link(&anna, album, LinkAccess::ViewAndAdd);
        let (library, events, directory, secrets) = signed_in(&server, &anna, 0);
        Self { library, events, server, anna, album, token, directory, _secrets: secrets }
    }

    fn send(&self, name: &str, files: &[Vec<u8>]) {
        self.server.send_as_guest(&self.token, name, files);
        self.server.guest_files(&self.anna);
    }

    fn load(&self, filter: GuestFileFilter) -> GuestList {
        self.library.load_guest_files(filter).expect("load");
        self.library.guest_files(filter)
    }

    fn wait_for_summary(&self, waiting: u32, refused: u32) {
        let wanted = GuestSummary { enabled: true, waiting, refused };
        wait_until(&self.events, || self.library.guest_summary() == Some(wanted));
    }

    fn library_count(&self) -> usize {
        self.library.timeline(&Scope::Library).expect("timeline").len()
    }
}

fn ids(files: &[GuestFile]) -> Vec<String> {
    files.iter().map(|file| file.id.clone()).collect()
}

fn rows(library: &Library, filter: GuestFileFilter) -> Vec<AssetRow> {
    library.timeline(&Scope::Guests(filter)).expect("rows")
}

#[test]
fn what_guests_send_shows_by_batch_and_leaves_nothing_on_the_disk() {
    let host = Host::new();
    host.wait_for_summary(0, 0);
    let odd = "Mia <b>&amp;</b> \u{1F496}";
    host.send("Ben", &[jpeg(1), jpeg(2)]);
    // The server keeps the second a batch began in, and two of the same come in any order.
    let second = OffsetDateTime::now_utc().unix_timestamp();
    while OffsetDateTime::now_utc().unix_timestamp() == second {
        std::thread::sleep(Duration::from_millis(20));
    }
    host.send(odd, &[jpeg(3), video(1), b"\xFF\xD8\xFF broken".to_vec()]);
    host.wait_for_summary(5, 0);
    assert!(!host.library.guest_files(WAITING).is_known, "nobody asked for them");

    let list = host.load(WAITING);

    assert!(list.is_known && list.is_current);
    let guests: Vec<_> = list.batches.iter().map(|batch| batch.guest.as_str()).collect();
    assert_eq!(guests, [odd, "Ben"], "the latest first");
    assert_eq!(list.batches[0].album.as_deref(), Some("Lake"));
    assert_eq!(list.batches[0].link.as_deref(), Some("Party"));
    assert_eq!(list.files.iter().map(|file| file.batch).collect::<Vec<_>>(), [0, 0, 0, 1, 1]);
    let shown = rows(&host.library, WAITING);
    assert_eq!(
        shown.iter().map(|row| row.key).collect::<Vec<_>>(),
        list.files.iter().map(|f| f.key).collect::<Vec<_>>()
    );
    let days: Vec<_> = shown.iter().map(|row| row.placed_time / 86_400).collect();
    assert_eq!(days, [0, 0, 0, -1, -1], "each batch is a section");

    let clip = list.files.iter().position(|file| file.is_video).expect("the video");
    assert_eq!(shown[clip].flags, flags::VIDEO);
    assert!(list.files[clip].duration_ms.is_some_and(|duration| duration >= 900), "{:?}", list.files[clip]);
    let broken = list.files.iter().find(|file| file.state == GuestFileState::Unreadable).expect("the broken one").key;
    assert!(matches!(host.library.image(broken, ImageSize::Regular), Err(Error::NotKept)));
    assert_eq!(host.library.placeholder(broken).expect("no placeholder"), None);

    let still = shown.last().expect("a photo");
    assert!(matches!(host.library.kept_image(still.key, ImageSize::Full), Err(Error::NotKept)));
    let image = host.library.image(still.key, ImageSize::Regular).expect("its picture");
    assert_eq!((image.version, host.library.version(still.key).expect("version")), (still.version, still.version));
    assert!(host.library.kept_image(still.key, ImageSize::Full).expect("the thumbnail").stands_in);
    assert!(!host.library.kept_image(still.key, ImageSize::Regular).expect("the thumbnail").stands_in);
    host.library.image(still.key, ImageSize::Full).expect("the large one");
    host.library.image(shown[clip].key, ImageSize::Full).expect("a frame");
    assert!(host.library.placeholder(still.key).expect("placeholder").is_some());
    assert!(matches!(host.library.details(still.key), Err(Error::UnknownAsset)), "nothing else knows it");
    assert!(host.library.video_url(shown[clip].key, false, crate::VideoExtent::default()).is_err());
    let files = walk(&paths(&host.directory).cache);
    let known = ids(&list.files);
    assert!(files.iter().all(|file| !known.iter().any(|id| file.to_string_lossy().contains(id))), "{files:?}");
    assert_eq!(files.len(), 0, "{files:?}");

    host.library.forget_guest_files();
    assert_eq!(host.library.guest_files(WAITING), GuestList::default());
    assert!(matches!(host.library.image(still.key, ImageSize::Regular), Err(Error::UnknownAsset)));
    assert!(host.library.guest_summary().is_some(), "that there is something is still known");
    let again = host.load(WAITING);
    assert!(again.files.iter().all(|file| shown.iter().all(|row| row.key != file.key)), "no key stands for two files");
}

#[test]
fn a_decision_shows_at_once_and_reaches_the_library() {
    let host = Host::new();
    host.send("Ben", &[jpeg(1), jpeg(2), jpeg(3)]);
    let list = host.load(WAITING);
    let picture = |file: &GuestFile| host.library.kept_image(file.key, ImageSize::Regular);
    for file in &list.files {
        host.library.image(file.key, ImageSize::Regular).expect("a picture");
    }
    let all = ids(&list.files);

    host.library.decide_guest_files(&all[..1], GuestDecision::Accept).expect("accept");
    assert_eq!(ids(&host.library.guest_files(WAITING).files), all[1..]);
    assert!(host.library.guest_files(WAITING).is_current);
    assert!(matches!(picture(&list.files[0]), Err(Error::UnknownAsset)), "its picture went with it");
    assert!(picture(&list.files[1]).is_ok());
    wait_until(&host.events, || host.library_count() == 1);

    host.library.decide_guest_files(&all[1..], GuestDecision::Refuse).expect("refuse");
    host.wait_for_summary(0, 2);
    assert_eq!(host.library.guest_files(WAITING).files, []);
    let refused = host.load(REFUSED);
    let mut found = ids(&refused.files);
    found.sort();
    let mut expected = all[1..].to_vec();
    expected.sort();
    assert_eq!(found, expected);

    host.library.decide_guest_files(&all[1..2], GuestDecision::Restore).expect("restore");
    assert_eq!(ids(&host.library.guest_files(REFUSED).files), all[2..]);
    host.library.decide_guest_files(&all[2..], GuestDecision::Delete).expect("delete");
    host.wait_for_summary(1, 0);
    assert_eq!(ids(&host.load(WAITING).files), all[1..2]);
    assert_eq!(host.library_count(), 1);
}

#[test]
fn what_was_decided_elsewhere_is_told_and_the_list_is_read_again() {
    let host = Host::new();
    host.send("Ben", &[jpeg(1), jpeg(2)]);
    let all = ids(&host.load(WAITING).files);
    host.server.call(&host.anna, reqwest::Method::POST, "guest-files/refuse", Some(json!({ "fileIds": &all[..1] })));

    let refused = host.library.decide_guest_files(&all, GuestDecision::Accept).expect_err("one is gone");

    assert_eq!(refused.kind(), ErrorKind::GuestFilesGone);
    let list = host.library.guest_files(WAITING);
    assert_eq!((ids(&list.files), list.is_current), (all[1..].to_vec(), true), "nothing of it was done");
    host.library.decide_guest_files(&all[1..], GuestDecision::Accept).expect("the rest");
    assert_eq!(
        host.library.decide_guest_files(&["?".to_owned()], GuestDecision::Accept).expect_err("none").kind(),
        ErrorKind::GuestFilesGone
    );
}

#[test]
fn without_album_or_link_or_leave_for_guests_what_is_there_can_still_be_decided_about() {
    let host = Host::new();
    host.send("Ben", &[jpeg(1), jpeg(2)]);
    let all = ids(&host.load(WAITING).files);

    host.server.command(&host.anna, Command::DeleteAlbum(AlbumSelection { album_id: host.album }));
    host.server.let_guests_add(false);
    host.library.refresh();
    let gone = Some(GuestSummary { enabled: false, waiting: 2, refused: 0 });
    wait_until(&host.events, || host.library.guest_summary() == gone);

    let list = host.load(WAITING);
    assert_eq!(list.batches[0].album, None);
    host.library.decide_guest_files(&all, GuestDecision::Accept).expect("accept");
    wait_until(&host.events, || host.library_count() == 2);
}

#[test]
fn nothing_is_decided_without_the_server() {
    let mut host = Host::new();
    host.send("Ben", &[jpeg(1)]);
    let list = host.load(WAITING);
    let all = ids(&list.files);
    host.server.stop();

    let failed = host.library.decide_guest_files(&all, GuestDecision::Accept).expect_err("offline");

    assert_eq!(failed.kind(), ErrorKind::Offline);
    let kept = host.library.guest_files(WAITING);
    assert_eq!(kept.files, list.files);
    assert!(kept.is_known && !kept.is_current);
    assert_eq!(host.library.queue().expect("queue").pending, 0);

    host.server.restart();
    assert!(host.load(WAITING).is_current);
    host.library.sign_out().expect("sign out");
    assert_eq!(host.library.guest_files(WAITING), GuestList::default());
    assert_eq!(host.library.guest_summary(), None);
    assert!(matches!(host.library.load_guest_files(WAITING), Err(Error::SignedOut)));
}

fn file(id: Uuid, batch: Uuid) -> Value {
    json!({
        "id": id, "batchId": batch, "state": "ready", "filename": "IMG", "bytes": 1,
        "sentAt": "2026-12-20T10:00:00Z", "refusedAt": null, "deletedAt": "2027-12-20T10:00:00Z", "kind": "image",
        "width": 4, "height": 0, "durationMs": null, "takenAt": null, "thumbhash": null, "duplicate": null,
    })
}

fn page(files: &[(Uuid, Uuid)], has_more: bool) -> ResponseTemplate {
    let mut seen = HashSet::new();
    let batches: Vec<_> = files
        .iter()
        .map(|(_, batch)| batch)
        .filter(|batch| seen.insert(**batch))
        .map(|id| json!({ "id": id, "guestName": "Ben", "createdAt": "2026-12-20T10:00:00Z", "album": null, "linkLabel": null }))
        .collect();
    let files: Vec<_> = files.iter().map(|(id, batch)| file(*id, *batch)).collect();
    ResponseTemplate::new(200).set_body_json(
        json!({ "enabled": true, "waiting": files.len(), "refused": 0, "files": files, "batches": batches, "hasMore": has_more }),
    )
}

async fn pages(server: &MockServer, offset: &str, answer: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path("/api/guest-files"))
        .and(query_param("offset", offset))
        .and(query_param("limit", "500"))
        .respond_with(answer)
        .mount(server)
        .await;
}

fn library_of(server: &MockServer) -> (Library, Receiver<Event>, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    // Its photo is there only when everything else the sync asks for was answered.
    wait_until(&events, || library.timeline(&Scope::Library).expect("timeline").len() == 1);
    (library, events, directory)
}

#[test]
fn reads_every_page_and_keeps_batches_together() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let [first, second, third] = [1, 2, 3].map(Uuid::from_u128);
    let [late, early] = [10, 11].map(Uuid::from_u128);
    let server = runtime.block_on(async {
        let server = one_user().await;
        pages(&server, "0", page(&[(first, late), (second, early)], true)).await;
        // One came in meanwhile, so one shows again.
        pages(&server, "500", page(&[(second, early), (third, late)], false)).await;
        server
    });
    let (library, _events, _directory) = library_of(&server);

    library.load_guest_files(WAITING).expect("load");

    let list = library.guest_files(WAITING);
    assert_eq!(ids(&list.files), [first, third, second].map(|id| id.to_string()));
    assert_eq!(list.files.iter().map(|file| file.batch).collect::<Vec<_>>(), [0, 0, 1]);
    let ratios: Vec<_> = rows(&library, WAITING).iter().map(|row| row.ratio.to_bits()).collect();
    assert_eq!(ratios, [1.0_f32.to_bits(); 3], "no shape is made up");
}

#[test]
fn what_came_before_a_part_that_fails_is_done() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let batch = Uuid::from_u128(9_999);
    let files: Vec<_> = (1..=501).map(|number| (Uuid::from_u128(number), batch)).collect();
    let unready = files[500];
    let server = runtime.block_on(async {
        let server = one_user().await;
        let begun = AtomicUsize::new(0);
        let (all, rest) = (page(&files, false), page(&[unready], false));
        let list =
            move |_: &Request| if begun.fetch_add(1, Ordering::SeqCst) == 0 { all.clone() } else { rest.clone() };
        Mock::given(path("/api/guest-files")).and(query_param("limit", "500")).respond_with(list).mount(&server).await;
        let decide = |request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).expect("json");
            match body["fileIds"].as_array().expect("ids").len() {
                500 => ResponseTemplate::new(204),
                _ => ResponseTemplate::new(409)
                    .set_body_json(json!({ "error": "guest_files_not_ready", "message": "not yet" })),
            }
        };
        Mock::given(path("/api/guest-files/refuse")).respond_with(decide).mount(&server).await;
        server
    });
    let (library, _events, _directory) = library_of(&server);
    library.load_guest_files(WAITING).expect("load");
    let all = ids(&library.guest_files(WAITING).files);
    assert_eq!(all.len(), 501);

    let failed = library.decide_guest_files(&all, GuestDecision::Refuse).expect_err("the last part fails");

    assert_eq!(failed.kind(), ErrorKind::GuestFilesNotReady);
    let list = library.guest_files(WAITING);
    assert_eq!((ids(&list.files), list.is_current), (vec![unready.0.to_string()], true));
}

#[test]
fn a_server_that_knows_no_guests_has_nothing_of_them() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let (library, _events, _directory) = library_of(&server);

    assert_eq!(library.guest_summary(), None);
    assert!(library.load_guest_files(WAITING).is_err());
    assert_eq!(library.guest_files(WAITING), GuestList::default());
}

#[test]
fn an_answer_that_comes_after_signing_out_is_not_kept() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let answer = page(&[(Uuid::from_u128(1), Uuid::from_u128(2))], false);
    let (server, asked, go) = runtime.block_on(holding_back("/api/guest-files".to_owned(), answer));
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    std::thread::scope(|scope| {
        let loading = scope.spawn(|| library.load_guest_files(WAITING));
        asked.recv_timeout(Duration::from_secs(10)).expect("on its way");
        library.end_session();
        crate::guests::forget(&library.inner);
        drop(go);
        assert!(matches!(loading.join().expect("no panic"), Err(Error::SignedOut)));
    });
    assert_eq!(library.guest_files(WAITING), GuestList::default());
    assert_eq!(library.guest_summary(), None);
}
