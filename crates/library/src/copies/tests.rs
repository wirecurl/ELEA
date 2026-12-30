use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use serde_json::{Value, json};
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::elea::server_tests::{key_of, settle, signed_in, walk};
use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, eventually, open, paths, queue, wait_until};
use crate::elea::version_tests::keep_there;
use crate::{Editor, Scope, Setting};

const ORDER: Uuid = Uuid::from_u128(7);

fn wish(longest_side: Option<u32>) -> CopyWish {
    CopyWish { longest_side, keep_place: false, text: None, versions: Vec::new() }
}

fn assets<const N: usize>() -> [Uuid; N] {
    std::array::from_fn(|n| Uuid::from_u128(n as u128 + 1))
}

/// An order the server took, asked for without long waits.
fn order(server: &MockServer, assets: &[Uuid]) -> CopyOrder {
    let items = assets.iter().map(|&asset| Item { asset, version: None }).collect();
    order_of(server, items, wish(Some(2048)))
}

fn order_of(server: &MockServer, items: Vec<Item>, wish: CopyWish) -> CopyOrder {
    let base = elea_immich::parse_server_address(&server.uri()).expect("address");
    CopyOrder {
        client: elea::Client::new(base, "token").expect("client"),
        wish,
        file_name: None,
        items: items.clone(),
        run: Mutex::new(Run { id: Some(ORDER), ordered: items, saved: HashMap::new() }),
        pace: Pace {
            first: Duration::from_millis(5),
            longest: Duration::from_millis(20),
            bridge: Duration::from_millis(300),
        },
    }
}

fn refusal(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "error": code, "message": "" }))
}

fn progress(total: u32, made: u32, failed: &[Uuid]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "total": total, "made": made, "failed": failed }))
}

/// The copy of an asset, named after its id.
fn file(request: &Request) -> ResponseTemplate {
    let asset = request.url.path().rsplit('/').next().expect("an asset").to_owned();
    ResponseTemplate::new(200)
        .insert_header("content-disposition", format!("inline; filename=\"x\"; filename*=UTF-8''{asset}.jpg").as_str())
        .set_body_raw(asset, "image/jpeg")
}

async fn answers(server: &MockServer, verb: &str, address: &str, answer: impl Respond + 'static) {
    Mock::given(method(verb)).and(path_regex(format!("^/api/{address}$"))).respond_with(answer).mount(server).await;
}

async fn asked(server: &MockServer, verb: &str) -> Vec<Request> {
    let requests = server.received_requests().await.expect("the requests");
    requests.into_iter().filter(|request| request.method.as_str() == verb).collect()
}

/// Whoever is asked for the first `times` answers `first`, then `then`.
fn at_first(times: usize, first: ResponseTemplate, then: impl Respond + 'static) -> impl Respond + 'static {
    let asked = AtomicUsize::new(0);
    move |request: &Request| {
        if asked.fetch_add(1, Ordering::SeqCst) < times { first.clone() } else { then.respond(request) }
    }
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> =
        walk(directory).iter().map(|path| path.file_name().expect("a name").to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn named(asset: Uuid) -> String {
    format!("{asset}.jpg")
}

/// A library nobody signed in to, for an order that is there already.
fn library() -> (Library, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    (open(&paths(&directory), &MemorySecrets::default()).0, directory)
}

#[test]
fn saves_copies_and_never_replaces_a_file() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (first, second) = (server.upload(&anna, 1), server.upload(&anna, 2));
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 2);
    wait_until(&events, || library.makes_copies());
    assert_eq!(library.last_copies(), LastCopies { longest_side: Some(2048), text: String::new() });
    let keys = [first, second].map(|id| key_of(&library, &Scope::Library, id));
    let target = tempfile::tempdir().expect("temp dir");
    let control = CopyControl::default();

    let one =
        CopyWish { longest_side: Some(4096), keep_place: true, text: Some("Anna".to_owned()), versions: Vec::new() };
    let order = library.order_copies(&keys[..1], &one, &control).expect("an order");
    let suggested = order.file_name().expect("a name").to_owned();
    assert!(suggested.ends_with("-4096.jpg"), "{suggested}");
    let chosen = CopyTarget::File(target.path().join(&suggested));
    let saved = library.save_copies(&order, &chosen, &control);
    assert!(saved.error.is_none(), "{:?}", saved.error);
    assert_eq!((saved.files, saved.missing), (vec![target.path().join(&suggested)], 0));
    let bytes = std::fs::read(target.path().join(&suggested)).expect("the copy");
    assert_eq!(&bytes[..2], b"\xff\xd8");
    assert_eq!(control.progress(), CopyingProgress { total: 1, made: 1, fetched: 1, part: 0.0 });
    assert_eq!(library.last_copies(), LastCopies { longest_side: Some(4096), text: "Anna".to_owned() });

    let folder = CopyTarget::Folder(target.path().to_owned());
    for round in 1..=2 {
        let order = library.order_copies(&keys, &wish(Some(4096)), &control).expect("an order");
        assert_eq!(order.file_name(), None);
        let saved = library.save_copies(&order, &folder, &control);
        assert!(saved.error.is_none(), "{:?}", saved.error);
        assert_eq!((saved.files.len(), saved.missing), (2, 0));
        assert_eq!(walk(target.path()).len(), 1 + 2 * round);
    }
    assert_eq!(std::fs::read(target.path().join(&suggested)).expect("the first copy"), bytes);
    assert_eq!(library.last_copies().text, "Anna", "one without a text does not forget it");

    // Signing in again keeps what was wanted, signing out forgets it.
    library.sign_in_elea(&server.url, "anna", PASSWORD, "again").expect("sign in");
    assert_eq!(library.last_copies().longest_side, Some(4096));
    library.sign_out().expect("sign out");
    assert_eq!(library.last_copies(), LastCopies::default());
    assert!(matches!(library.order_copies(&keys, &one, &control), Err(Error::Unsupported)));
}

#[test]
fn a_smaller_video_says_nothing_about_photos() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let clip = server.upload_video(&anna);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    wait_until(&events, || library.makes_copies());
    let key = key_of(&library, &Scope::Library, clip);
    let target = tempfile::tempdir().expect("temp dir");
    let control = CopyControl::default();
    let order = library.order_copies(&[key], &wish(None), &control).expect("an order");
    assert_eq!(order.file_name(), Some("CLIP.mp4"));
    let order_of_light = library.order_copies(&[key], &wish(Some(2048)), &control).expect("an order");
    assert_eq!(order_of_light.file_name(), Some("CLIP-light.mp4"));
    assert_eq!(library.last_copies().longest_side, None);
    let saved = library.save_copies(&order, &CopyTarget::Folder(target.path().to_owned()), &control);
    assert_eq!(saved.files, [target.path().join("CLIP.mp4")], "{:?}", saved.error);
}

#[test]
fn the_server_first_hears_of_what_was_changed() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let id = server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    wait_until(&events, || library.makes_copies());
    settle(&events);
    let key = key_of(&library, &Scope::Library, id);
    server.stop();
    library.set_favorite(&[key], true).expect("queued");
    let control = CopyControl::default();
    let refused = library.order_copies(&[key], &wish(None), &control).expect_err("it has not heard of it");
    assert!(matches!(refused, Error::HeldUp(ErrorKind::Offline)), "{refused:?}");
    server.restart();
    eventually(|| library.order_copies(&[key], &wish(None), &control).is_ok());
    assert_eq!(queue(&library).pending, 0);
    assert!(server.asset(&anna, id).expect("the photo").favourite);
}

#[tokio::test]
async fn one_the_server_could_not_make_does_not_keep_the_others() {
    let server = MockServer::start().await;
    let all @ [first, failed, gone, last] = assets();
    let done = progress(4, 3, &[failed]);
    answers(&server, "GET", &format!("copies/{ORDER}"), at_first(2, progress(4, 1, &[]), done)).await;
    answers(&server, "GET", &format!("copies/{ORDER}/files/{gone}"), refusal(404, "asset_not_found")).await;
    answers(&server, "GET", &format!("copies/{ORDER}/files/.*"), file).await;
    let target = tempfile::tempdir().expect("temp dir");
    let control = CopyControl::default();
    order(&server, &all).save(&CopyTarget::Folder(target.path().to_owned()), &control).await.expect("saved");
    assert_eq!(names(target.path()), [named(first), named(last)]);
    assert_eq!(control.progress(), CopyingProgress { total: 4, made: 4, fetched: 4, part: 0.0 });
}

#[tokio::test]
async fn copies_the_server_gave_up_are_ordered_again_but_for_those_that_are_there() {
    let server = MockServer::start().await;
    let all @ [first, second] = assets();
    let again = Uuid::from_u128(8);
    answers(&server, "GET", &format!("copies/{ORDER}"), progress(2, 2, &[])).await;
    answers(&server, "GET", &format!("copies/{ORDER}/files/{first}"), file).await;
    answers(&server, "GET", &format!("copies/{ORDER}/files/{second}"), refusal(404, "copy_not_found")).await;
    answers(&server, "POST", "copies", ResponseTemplate::new(201).set_body_json(json!({ "id": again }))).await;
    answers(&server, "GET", &format!("copies/{again}"), progress(1, 1, &[])).await;
    answers(&server, "GET", &format!("copies/{again}/files/.*"), file).await;
    let target = tempfile::tempdir().expect("temp dir");
    let control = CopyControl::default();
    order(&server, &all).save(&CopyTarget::Folder(target.path().to_owned()), &control).await.expect("saved");
    assert_eq!(names(target.path()), [named(first), named(second)]);
    assert_eq!(control.progress(), CopyingProgress { total: 2, made: 2, fetched: 2, part: 0.0 });
    let ordered: Vec<Value> =
        asked(&server, "POST").await.iter().map(|request| request.body_json().expect("an order")).collect();
    assert_eq!(ordered, [json!({ "assetIds": [second], "longestSide": 2048, "keepPlace": false, "text": null })]);
}

#[tokio::test]
async fn copies_that_get_lost_again_and_again_are_given_up() {
    let server = MockServer::start().await;
    answers(&server, "GET", "copies/.*", refusal(404, "copy_not_found")).await;
    answers(&server, "POST", "copies", ResponseTemplate::new(201).set_body_json(json!({ "id": ORDER }))).await;
    let target = tempfile::tempdir().expect("temp dir");
    let folder = CopyTarget::Folder(target.path().to_owned());
    let lost = order(&server, &assets::<1>()).save(&folder, &CopyControl::default()).await.expect_err("lost");
    assert_eq!(lost.kind(), ErrorKind::CopiesGone);
    assert_eq!(asked(&server, "POST").await.len(), 3);
}

#[tokio::test]
async fn a_server_out_of_reach_for_a_moment_does_not_matter() {
    let server = MockServer::start().await;
    let [asset] = assets();
    let away = ResponseTemplate::new(502).set_body_string("<h1>Bad gateway</h1>");
    let done = progress(1, 1, &[]);
    answers(&server, "GET", &format!("copies/{ORDER}"), at_first(3, away.clone(), done)).await;
    answers(&server, "GET", &format!("copies/{ORDER}/files/.*"), at_first(3, away, file)).await;
    let target = tempfile::tempdir().expect("temp dir");
    let folder = CopyTarget::Folder(target.path().to_owned());
    order(&server, &[asset]).save(&folder, &CopyControl::default()).await.expect("saved");
    assert_eq!(names(target.path()), [named(asset)]);
}

#[test]
fn goes_on_with_what_is_left_once_the_server_is_back() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(MockServer::start());
    let all @ [first, second] = assets();
    let is_back = Arc::new(AtomicUsize::new(0));
    let back = Arc::clone(&is_back);
    let answer = move |request: &Request| {
        if back.load(Ordering::SeqCst) == 0 { ResponseTemplate::new(503) } else { file(request) }
    };
    runtime.block_on(async {
        answers(&server, "GET", &format!("copies/{ORDER}"), progress(2, 2, &[])).await;
        answers(&server, "GET", &format!("copies/{ORDER}/files/{first}"), file).await;
        answers(&server, "GET", &format!("copies/{ORDER}/files/{second}"), answer).await;
        answers(&server, "DELETE", &format!("copies/{ORDER}"), ResponseTemplate::new(204)).await;
    });
    let (library, _directory) = library();
    let order = order(&server, &all);
    let target = tempfile::tempdir().expect("temp dir");
    let folder = CopyTarget::Folder(target.path().to_owned());

    let saved = library.save_copies(&order, &folder, &CopyControl::default());
    assert_eq!(saved.error.map(|error| error.kind()), Some(ErrorKind::Offline));
    assert_eq!((saved.files, saved.missing), (vec![target.path().join(named(first))], 1));
    assert!(runtime.block_on(asked(&server, "DELETE")).is_empty(), "the server keeps them for now");

    is_back.store(1, Ordering::SeqCst);
    let saved = library.save_copies(&order, &folder, &CopyControl::default());
    assert!(saved.error.is_none());
    assert_eq!((saved.files.len(), saved.missing), (2, 0));
    assert_eq!(names(target.path()), [named(first), named(second)], "none is there twice");
    eventually(|| runtime.block_on(asked(&server, "DELETE")).len() == 1);
}

#[test]
fn stopping_keeps_what_is_there_and_nothing_half() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(MockServer::start());
    let all @ [first, second] = assets();
    runtime.block_on(async {
        answers(&server, "GET", &format!("copies/{ORDER}"), progress(2, 2, &[])).await;
        answers(&server, "GET", &format!("copies/{ORDER}/files/{first}"), file).await;
        let slow = |request: &Request| file(request).set_delay(Duration::from_secs(60));
        answers(&server, "GET", &format!("copies/{ORDER}/files/{second}"), slow).await;
        answers(&server, "DELETE", &format!("copies/{ORDER}"), ResponseTemplate::new(204)).await;
    });
    let (library, _directory) = library();
    let target = tempfile::tempdir().expect("temp dir");
    let control = CopyControl::default();
    let saved = std::thread::scope(|scope| {
        scope.spawn(|| {
            eventually(|| control.progress().fetched == 1);
            control.stop();
        });
        library.save_copies(&order(&server, &all), &CopyTarget::Folder(target.path().to_owned()), &control)
    });
    assert_eq!(saved.error.map(|error| error.kind()), Some(ErrorKind::Cancelled));
    assert_eq!((saved.files, saved.missing), (vec![target.path().join(named(first))], 1));
    assert_eq!(names(target.path()), [named(first)]);
    eventually(|| runtime.block_on(asked(&server, "DELETE")).len() == 1);
}

#[test]
fn a_folder_that_goes_away_takes_its_copies_along() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(MockServer::start());
    let all @ [_, second] = assets();
    let target = tempfile::tempdir().expect("temp dir");
    let folder = target.path().join("stick");
    std::fs::create_dir(&folder).expect("a folder");
    let goes = folder.clone();
    let pulled = move |request: &Request| {
        std::fs::remove_dir_all(&goes).expect("the folder goes");
        file(request)
    };
    runtime.block_on(async {
        answers(&server, "GET", &format!("copies/{ORDER}"), progress(2, 2, &[])).await;
        answers(&server, "GET", &format!("copies/{ORDER}/files/{second}"), pulled).await;
        answers(&server, "GET", &format!("copies/{ORDER}/files/.*"), file).await;
        answers(&server, "DELETE", &format!("copies/{ORDER}"), ResponseTemplate::new(204)).await;
    });
    let (library, _directory) = library();
    let saved = library.save_copies(&order(&server, &all), &CopyTarget::Folder(folder), &CopyControl::default());
    assert_eq!(saved.error.map(|error| error.kind()), Some(ErrorKind::FolderGone));
    assert_eq!((saved.files, saved.missing), (Vec::new(), 2));
}

#[tokio::test]
async fn what_the_server_refuses_is_told_apart() {
    let target = tempfile::tempdir().expect("temp dir");
    let folder = CopyTarget::Folder(target.path().to_owned());
    for (answer, kind) in [
        (refusal(400, "copy_too_large"), ErrorKind::CopiesTooLarge),
        (refusal(507, "insufficient_storage"), ErrorKind::ServerFull),
        (refusal(401, "unauthenticated"), ErrorKind::SignedOut),
        (ResponseTemplate::new(200).set_body_string("please sign in"), ErrorKind::Other),
    ] {
        let server = MockServer::start().await;
        answers(&server, "GET", "copies/.*", answer).await;
        let refused = order(&server, &assets::<1>()).save(&folder, &CopyControl::default()).await.expect_err("refused");
        assert_eq!(refused.kind(), kind);
    }
    let server = MockServer::start().await;
    answers(&server, "GET", &format!("copies/{ORDER}"), progress(1, 1, &[])).await;
    let page = ResponseTemplate::new(200).set_body_string("please sign in");
    answers(&server, "GET", &format!("copies/{ORDER}/files/.*"), page).await;
    let refused = order(&server, &assets::<1>()).save(&folder, &CopyControl::default()).await.expect_err("no file");
    assert_eq!(refused.kind(), ErrorKind::Other);
    assert_eq!(names(target.path()), Vec::<String>::new());
}

/// The first pixel of a copy, by which the states of the test photo are told apart.
fn corner(file: &Path) -> [u8; 3] {
    image::open(file).expect("a picture").to_rgb8().get_pixel(4, 4).0
}

#[test]
fn copies_a_photo_in_several_states_whatever_it_shows() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload_quarters(&anna);
    keep_there(&server, &anna, photo, "Harder", 60.0);
    server.wait_for_picture(&anna, photo);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    wait_until(&events, || library.copies_versions());
    let key = key_of(&library, &Scope::Library, photo);
    let harder = library.versions(key).expect("versions").remove(0).edit;
    let mut editor: Editor = library.editor(key).expect("the editor");
    editor.set_amount(Setting::Exposure, -1.5);
    library.save_edit(key, &editor, None).expect("save");
    let shown = library.shown_state(key).expect("state");
    let target = tempfile::tempdir().expect("temp dir");
    let folder = CopyTarget::Folder(target.path().to_owned());
    let control = CopyControl::default();

    let all = CopyWish { versions: vec![shown, Some(harder.clone()), None], ..wish(Some(2048)) };
    for round in 0..2 {
        let order = library.order_copies(&[key], &all, &control).expect("an order");
        assert_eq!(order.file_name(), None, "they go into a folder");
        let saved = library.save_copies(&order, &folder, &control);
        assert!(saved.error.is_none(), "{:?}", saved.error);
        let numbered = |n: usize| match n + 3 * round {
            0 => "QUARTERS-2048.jpg".to_owned(),
            n => format!("QUARTERS-2048 ({}).jpg", n + 1),
        };
        assert_eq!(saved.files, [0, 1, 2].map(|n| target.path().join(numbered(n))), "a number each, never two");
        let [dark, hard, plain] = [0, 1, 2].map(|n| corner(&saved.files[n]));
        assert!(dark[0] + 20 < plain[0], "{dark:?} {plain:?}");
        assert!(hard[1] + 5 < plain[1] && hard != dark, "{hard:?} {plain:?}");
    }
    assert_eq!(control.progress(), CopyingProgress { total: 3, made: 3, fetched: 3, part: 0.0 });

    let one = CopyWish { versions: vec![Some(harder)], ..wish(Some(2048)) };
    let order = library.order_copies(&[key], &one, &control).expect("an order");
    assert_eq!(order.file_name(), Some("QUARTERS-2048.jpg"), "a single one is called as ever");
    let chosen = target.path().join("Lake.jpg");
    assert_eq!(library.save_copies(&order, &CopyTarget::File(chosen.clone()), &control).files, [chosen]);

    let never = Settings::of(json!({
        "mirrored": true, "quarterTurns": 1, "straighten": 0.0,
        "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
    }));
    let gone = library.order_copies(&[key], &CopyWish { versions: vec![never], ..wish(None) }, &control);
    assert_eq!(gone.expect_err("it never had it").kind(), ErrorKind::VersionGone);
    let two = library.order_copies(&[key, key], &one, &control);
    assert!(matches!(two, Err(Error::Unsupported)), "versions are of one photo");
}

#[tokio::test]
async fn versions_that_got_lost_are_ordered_again_by_what_they_are() {
    let server = MockServer::start().await;
    let [asset] = assets();
    let again = Uuid::from_u128(8);
    let made = |total: u32, made: u32, failed: &[u32]| {
        let body = json!({ "total": total, "made": made, "failed": [], "failedVersions": failed });
        ResponseTemplate::new(200).set_body_json(body)
    };
    let picture = |name: &str, content: &str| {
        let name = format!("inline; filename=\"x\"; filename*=UTF-8''{name}");
        ResponseTemplate::new(200)
            .insert_header("content-disposition", name.as_str())
            .set_body_raw(content.to_owned(), "image/jpeg")
    };
    let place = |n: &str| wiremock::matchers::query_param("version", n.to_owned());
    let of = |id: Uuid| path_regex(format!("^/api/copies/{id}/files/{asset}$"));
    answers(&server, "GET", &format!("copies/{ORDER}"), made(4, 3, &[1])).await;
    Mock::given(of(ORDER)).and(place("0")).respond_with(picture("a.jpg", "first")).mount(&server).await;
    Mock::given(of(ORDER)).respond_with(refusal(404, "copy_not_found")).mount(&server).await;
    answers(&server, "POST", "copies", ResponseTemplate::new(201).set_body_json(json!({ "id": again }))).await;
    answers(&server, "GET", &format!("copies/{again}"), made(3, 2, &[0])).await;
    Mock::given(of(again)).and(place("1")).respond_with(picture("a%20%282%29.jpg", "third")).mount(&server).await;
    Mock::given(of(again)).and(place("2")).respond_with(picture("a%20%283%29.jpg", "last")).mount(&server).await;

    let target = tempfile::tempdir().expect("temp dir");
    let crop = json!({ "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 });
    let turned = |quarters: u8| {
        Settings::of(json!({
            "mirrored": false, "quarterTurns": quarters, "straighten": 0.0, "crop": crop, "of_later": true,
        }))
    };
    let versions = vec![turned(1), turned(2), turned(3), None];
    let items = (0..versions.len()).map(|n| Item { asset, version: Some(n) }).collect();
    let order = order_of(&server, items, CopyWish { versions, ..wish(None) });
    let control = CopyControl::default();
    order.save(&CopyTarget::Folder(target.path().to_owned()), &control).await.expect("saved");
    let content = |name: &str| std::fs::read_to_string(target.path().join(name)).expect("a file");
    assert_eq!(["a.jpg", "a (2).jpg", "a (3).jpg"].map(content), ["first", "third", "last"]);
    assert_eq!(control.progress(), CopyingProgress { total: 4, made: 4, fetched: 4, part: 0.0 });
    let ordered: Value = asked(&server, "POST").await[0].body_json().expect("an order");
    let state = |quarters: u8| json!({ "edit": turned(quarters) });
    let plain = json!({ "edit": { "mirrored": false, "quarterTurns": 0, "straighten": 0.0, "crop": crop } });
    assert_eq!(ordered["versions"], json!([state(2), state(3), plain]), "with what only a later app knows");
    assert_eq!(ordered["assetIds"], json!([asset]));
}

#[test]
fn a_version_never_gets_two_numbers() {
    let target = tempfile::tempdir().expect("temp dir");
    std::fs::write(target.path().join("a (2).jpg"), "there").expect("a file");
    let name = |name: &str, version| free_name(target.path(), name.to_owned(), version);
    assert_eq!(name("a (2).jpg", Some(1)), "a.jpg", "which the folder numbers then");
    assert_eq!(name("a (2).jpg", Some(2)), "a.jpg", "also where one before it failed");
    assert_eq!(name("a (3).jpg", Some(2)), "a (3).jpg");
    assert_eq!(name("a (2).jpg", Some(0)), "a (2).jpg", "that one is of the photo");
    assert_eq!(name("a (2).jpg", None), "a (2).jpg");
}

#[tokio::test]
async fn a_chosen_name_keeps_the_kind_of_the_file() {
    let server = MockServer::start().await;
    let order = CopyOrder { file_name: Some("IMG_1-light.mp4".to_owned()), ..order(&server, &assets::<1>()) };
    let folder = Path::new("/home/anna");
    for (chosen, made, name) in [
        ("Lake.mp4", "IMG_1-light.mp4", "Lake.mp4"),
        ("Lake.MP4", "IMG_1-light.mp4", "Lake.MP4"),
        ("Lake", "IMG_1-light.mp4", "Lake.mp4"),
        ("Lake.mp4", "IMG_1.mov", "Lake.mov"),
        ("At 7.30", "IMG_1.mov", "At 7.30.mov"),
        (".mp4", "IMG_1.mp4", ".mp4.mp4"),
    ] {
        assert_eq!(order.chosen(&folder.join(chosen), made), Some((folder, name.to_owned())), "{chosen} for {made}");
    }
}

#[test]
fn reads_the_name_the_server_gives() {
    let name = |header: &str| given_name(&HeaderValue::from_str(header).expect("a header"));
    assert_eq!(name("inline; filename=\"K_ln.jpg\"; filename*=UTF-8''K%C3%B6ln+1.jpg").as_deref(), Some("Köln+1.jpg"));
    for none in [
        "inline",
        "inline; filename=\"a.jpg\"",
        "inline; filename*=UTF-8''",
        "inline; filename*=UTF-8''%C3",
        "inline; filename*=UTF-8''a%4",
    ] {
        assert_eq!(name(none), None, "{none}");
    }
}
