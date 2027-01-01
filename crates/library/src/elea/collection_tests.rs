//! How a store from before collections comes to know of each photo where it belongs, whatever the server and the network
//! do, and the search within one.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use elea_protocol::Collection;
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::server_tests::{DEVICE, one_user};
use super::testing::{MemorySecrets, PASSWORD, open, paths, queue, wait_for};
use crate::{Collections, ErrorKind, Event, Library, PhotoSearch, Scope, SearchFilters, flags};

/// What the server says to the address asked, by the cursor of a sync.
type Answers = Arc<dyn Fn(Option<&str>) -> ResponseTemplate + Send + Sync>;

/// Answers as the test wants at the moment, and keeps what it was asked.
#[derive(Clone)]
struct Said {
    answers: Arc<Mutex<Answers>>,
    asked: Arc<Mutex<Vec<Option<String>>>>,
}

impl Said {
    fn new(answer: ResponseTemplate) -> Self {
        Self { answers: Arc::new(Mutex::new(Arc::new(move |_| answer.clone()))), asked: Arc::default() }
    }

    fn say(&self, answers: impl Fn(Option<&str>) -> ResponseTemplate + Send + Sync + 'static) {
        *self.answers.lock().expect("lock") = Arc::new(answers);
    }

    fn asked(&self) -> Vec<Option<String>> {
        std::mem::take(&mut *self.asked.lock().expect("lock"))
    }
}

impl Respond for Said {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let after = request.url.query_pairs().find(|(name, _)| name == "after").map(|(_, cursor)| cursor.into_owned());
        let answers = Arc::clone(&self.answers.lock().expect("lock"));
        self.asked.lock().expect("lock").push(after.clone());
        answers(after.as_deref())
    }
}

fn refusal(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "error": code, "message": "" }))
}

fn none() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!([]))
}

/// A server that is brought up to date, and a library signed in there with three photos.
struct Home {
    runtime: tokio::runtime::Runtime,
    server: MockServer,
    user: Uuid,
    photos: [Uuid; 3],
    sync: Said,
    collections: Said,
    directory: tempfile::TempDir,
    secrets: MemorySecrets,
}

impl Home {
    fn new() -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let server = runtime.block_on(one_user());
        let (sync, collections) = (Said::new(refusal(500, "internal")), Said::new(refusal(404, "not_found")));
        let ids = std::array::from_fn(|_| Uuid::now_v7());
        let home = Self {
            runtime,
            server,
            user: Uuid::now_v7(),
            photos: ids,
            sync,
            collections,
            directory: tempfile::tempdir().expect("temp dir"),
            secrets: MemorySecrets::default(),
        };
        home.runtime.block_on(async {
            for (address, said) in [("sync", &home.sync), ("collections", &home.collections)] {
                let mock = Mock::given(path(format!("/api/{address}"))).respond_with(said.clone());
                mock.with_priority(1).mount(&home.server).await;
            }
            let refused = Mock::given(path("/api/commands")).respond_with(refusal(503, "unavailable"));
            refused.with_priority(1).mount(&home.server).await;
        });
        home
    }

    /// As a server sends it that knows collections or, for `None`, one that does not.
    fn photo(&self, number: usize, traits: Option<Value>) -> Value {
        let mut asset = json!({
            "id": self.photos[number], "libraryId": self.user, "contributorId": self.user, "kind": "image",
            "capture": null, "place": null, "width": 4, "height": 3, "durationMs": null, "livePhoto": false,
            "cameraPhoto": true, "favourite": false, "archived": false, "caption": null, "trashedAt": null,
            "trashedBy": null, "display": "processed", "primaryResourceId": self.photos[number], "stackId": null,
            "thumbhash": null, "createdAt": "2024-12-20T10:00:00Z", "resources": [],
        });
        if let Some(traits) = traits {
            (asset["takenByContributor"], asset["traits"]) = (json!(true), traits);
        }
        asset
    }

    /// What a server from before collections says of the photos, and what it says of them later.
    fn before(&self) -> Vec<Value> {
        (0..3).map(|number| self.photo(number, None)).collect()
    }

    fn after(&self) -> Vec<Value> {
        (0..3).map(|number| self.photo(number, Some(json!({ "selfie": number == 1 })))).collect()
    }

    fn page(&self, assets: &[Value], cursor: &str, has_more: bool) -> ResponseTemplate {
        let user = json!({ "id": self.user, "name": "Anna" });
        let library = json!({ "id": self.user, "kind": "personal", "name": null, "members": [user] });
        ResponseTemplate::new(200).set_body_json(json!({
            "users": [], "libraries": [library], "stacks": [], "assets": assets, "albums": [], "albumAssets": [],
            "tombstones": [], "cursor": cursor, "hasMore": has_more, "trashDays": 30,
        }))
    }

    /// Says these pages, by the cursor before each, and refuses any other.
    fn says(&self, pages: &[(Option<&str>, ResponseTemplate)]) {
        let pages: Vec<_> = pages.iter().map(|(at, page)| (at.map(str::to_owned), page.clone())).collect();
        self.sync.say(move |cursor| {
            let page = pages.iter().find(|(at, _)| at.as_deref() == cursor);
            page.map_or_else(|| refusal(500, "internal"), |(_, page)| page.clone())
        });
    }

    fn open(&self) -> (Library, Receiver<Event>) {
        open(&paths(&self.directory), &self.secrets)
    }

    /// Signs in to the server from before collections, which sends everything.
    fn signed_in(&self) -> (Library, Receiver<Event>) {
        self.says(&[(None, self.page(&self.before(), "end", false)), (Some("end"), self.page(&[], "end", false))]);
        let (library, events) = self.open();
        library.sign_in_elea(&self.server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
        assert_eq!(ended(&events), None);
        assert_eq!((self.sync.asked(), self.collections.asked()), (vec![None], vec![None]));
        (library, events)
    }
}

/// Why the refresh under way failed, if it does.
fn ended(events: &Receiver<Event>) -> Option<ErrorKind> {
    match wait_for(events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..))) {
        Event::RefreshFailed(kind, _) => Some(kind),
        _ => None,
    }
}

fn refresh(library: &Library, events: &Receiver<Event>) -> Option<ErrorKind> {
    library.refresh();
    ended(events)
}

fn collections(library: &Library) -> Collections {
    library.collections().expect("collections")
}

fn counts(library: &Library) -> Option<Vec<(Collection, u32)>> {
    let all = collections(library).all?;
    Some(all.into_iter().map(|summary| (summary.collection, summary.count)).collect())
}

fn at(cursors: &[&str]) -> Vec<Option<String>> {
    cursors.iter().map(|cursor| (*cursor != "start").then(|| (*cursor).to_owned())).collect()
}

#[test]
fn an_update_reads_everything_once_more_goes_on_where_it_broke_off_and_then_never_again() {
    let home = Home::new();
    let (library, events) = home.signed_in();
    let first = library.timeline(&Scope::Library).expect("timeline")[0].key;
    library.set_favorite(&[first], true).expect("favourite");
    let assert_nothing_lost = |library: &Library| {
        let rows = library.timeline(&Scope::Library).expect("timeline");
        let favourites = rows.iter().filter(|row| row.flags & flags::FAVORITE != 0).map(|row| row.key);
        assert_eq!((rows.len(), favourites.collect::<Vec<_>>()), (3, vec![first]), "the change is still on top");
        assert_eq!(queue(library).pending, 1);
    };
    assert_nothing_lost(&library);

    home.collections.say(|_| none());
    let after = home.after();
    home.says(&[(Some("end"), home.page(&[], "end", false)), (None, home.page(&after[..1], "1", true))]);
    assert_eq!(refresh(&library, &events), Some(ErrorKind::Offline));
    assert_nothing_lost(&library);
    assert_eq!(
        collections(&library),
        Collections { all: None, is_told: Some(true), tells_contents: false, is_complete: false }
    );
    drop(library);

    let (library, events) = home.open();
    assert_eq!(
        collections(&library),
        Collections { all: None, is_told: Some(true), tells_contents: false, is_complete: false },
        "after a restart"
    );
    let (rest, nothing) = (home.page(&after[1..], "2", false), home.page(&[], "2", false));
    home.says(&[(Some("1"), rest), (Some("2"), nothing)]);
    for _ in 0..3 {
        assert_eq!(refresh(&library, &events), None);
    }
    assert_nothing_lost(&library);
    assert_eq!(counts(&library), Some(vec![(Collection::TakenByMe, 3), (Collection::Selfies, 1)]));
    assert_eq!(home.sync.asked(), at(&["end", "start", "1", "1", "2", "2"]));
    assert_eq!(home.collections.asked().len(), 1, "asked once");
}

#[test]
fn a_server_without_collections_is_not_read_again_until_it_knows_them() {
    let home = Home::new();
    let (library, events) = home.signed_in();
    for _ in 0..2 {
        assert_eq!(refresh(&library, &events), None);
    }
    assert_eq!(
        collections(&library),
        Collections { all: None, is_told: Some(false), tells_contents: false, is_complete: true }
    );
    assert_eq!((home.sync.asked(), home.collections.asked().len()), (at(&["end", "end"]), 2));

    // Brought up to date, it says nothing new of photos on its own.
    home.collections.say(|_| none());
    let nothing = home.page(&[], "new", false);
    home.says(&[
        (Some("end"), nothing.clone()),
        (None, home.page(&home.after(), "new", false)),
        (Some("new"), nothing),
    ]);
    for _ in 0..2 {
        assert_eq!(refresh(&library, &events), None);
    }
    assert_eq!(home.sync.asked(), at(&["end", "start", "new"]));
    assert_eq!(collections(&library).is_told, Some(true));
    assert_eq!(counts(&library).map(|all| all.len()), Some(2));
}

#[test]
fn an_answer_that_says_nothing_leaves_the_question_open_and_the_sync_is_no_failure_for_it() {
    let home = Home::new();
    let page = home.page(&home.before(), "end", false);
    home.sync.say(move |_| page.clone());
    let sign_in = ResponseTemplate::new(200).set_body_raw("<p>Sign in to the network", "text/html");
    let (library, events) = home.open();
    home.collections.say(|_| refusal(503, "unavailable"));
    library.sign_in_elea(&home.server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    assert_eq!(ended(&events), None);
    for answer in [refusal(429, "too_many_requests"), sign_in] {
        home.collections.say(move |_| answer.clone());
        assert_eq!(refresh(&library, &events), None);
        assert_eq!(
            collections(&library),
            Collections { all: None, is_told: None, tells_contents: false, is_complete: true }
        );
    }
    assert_eq!(home.sync.asked(), at(&["start", "end", "end"]));
}

#[test]
fn a_library_that_is_empty_or_told_from_the_start_is_not_asked_about() {
    let home = Home::new();
    let page = home.page(&[], "end", false);
    home.sync.say(move |_| page.clone());
    let (library, events) = home.open();
    library.sign_in_elea(&home.server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    assert_eq!(ended(&events), None);
    assert_eq!(
        collections(&library),
        Collections { all: Some(Vec::new()), is_told: None, tells_contents: false, is_complete: true }
    );
    let page = home.page(&home.after(), "end", false);
    home.sync.say(move |_| page.clone());
    assert_eq!(refresh(&library, &events), None);
    assert_eq!(counts(&library).map(|all| all.len()), Some(2));
    assert_eq!(home.collections.asked(), []);
}

#[test]
fn a_search_within_a_collection_keeps_its_results_apart() {
    let home = Home::new();
    let (library, events) = home.signed_in();
    home.collections.say(|_| none());
    let after = home.after();
    home.says(&[(Some("end"), home.page(&[], "end", false)), (None, home.page(&after, "end", false))]);
    assert_eq!(refresh(&library, &events), None);
    let [first, second, _] = home.photos;
    let found = move |request: &Request| {
        let query: Value = request.body_json().expect("a query");
        assert_eq!(query["text"], "beach");
        let id = match query.get("collection") {
            None => first,
            Some(collection) => {
                assert_eq!(collection, "selfies");
                second
            }
        };
        let asset = json!({
            "id": id, "libraryId": id, "contributorId": id, "kind": "image", "aspectRatio": 1.0, "thumbhash": null,
            "capture": null, "durationMs": null, "favourite": false, "livePhoto": false, "raw": false, "stack": null,
        });
        ResponseTemplate::new(200).set_body_json(json!({ "assets": [asset], "total": 1 }))
    };
    home.runtime.block_on(Mock::given(path("/api/search")).respond_with(found).with_priority(1).mount(&home.server));

    let everywhere = PhotoSearch { text: "beach".to_owned(), ..PhotoSearch::default() };
    let filters = SearchFilters { collection: Some(Collection::Selfies), ..SearchFilters::default() };
    let within = PhotoSearch { filters, ..everywhere.clone() };
    for (search, photo) in [(&everywhere, first), (&within, second)] {
        assert_eq!(&PhotoSearch::with_id(&search.id()), search);
        library.search(&search.id(), "en", 10).expect("search");
        let rows = library.timeline(&Scope::Search(search.id())).expect("results");
        let ids: Vec<String> = rows.iter().map(|row| library.asset_id(row.key).expect("id")).collect();
        assert_eq!(ids, [photo.to_string()]);
    }
    assert_eq!(library.timeline(&Scope::Search(everywhere.id())).expect("results").len(), 1, "still there");
}
