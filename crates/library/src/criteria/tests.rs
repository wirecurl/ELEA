use std::sync::mpsc::Receiver;

use elea_protocol::{
    AlbumMemberRole, Command, KeywordChange, KeywordsMatch, PeopleMatch, RuleCamera, RuleTime, RuleYear,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{AlbumCriteria, Criterion, unset};
use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, User, eventually, open, paths, wait_until};
use crate::{AlbumRule, AlbumSummary, ErrorKind, Event, Library, PhotoCollection, Scope};

const ANNA: &str = "0199c2a4-0000-7000-8000-00000000000a";
const BEN: &str = "0199c2a4-0000-7000-8000-00000000000b";

fn told(rule: Value, gone: Value) -> AlbumCriteria {
    let fields: Map<String, Value> = serde_json::from_value(rule).expect("an object");
    AlbumCriteria::told(fields, &serde_json::from_value(gone).expect("gone"))
}

fn nothing() -> Value {
    json!({ "people": [], "places": [], "albums": [] })
}

fn json_of(criteria: &AlbumCriteria) -> Value {
    serde_json::from_str(&criteria.to_json()).expect("json")
}

#[test]
fn a_new_album_has_no_criteria_until_one_is_chosen() {
    let criteria = AlbumCriteria::default();
    assert!(!criteria.is_set() && !criteria.is_newer() && !criteria.has_unknown());
    assert_eq!(criteria.unreadable(), []);

    let any = AlbumRule { people_match: PeopleMatch::Any, ..unset() };
    assert!(!criteria.clone().with(any).is_set(), "how many of nobody is no criterion");
    assert!(criteria.with(AlbumRule { favourites: true, ..unset() }).is_set());
}

#[test]
fn what_this_version_does_not_know_stays_as_it_is() {
    let criteria = told(
        json!({
            "version": 1, "scope": "all", "people": [ANNA], "time": { "type": "season", "season": "summer" },
            "kind": "panorama", "weather": ["rain"], "indoors": false,
        }),
        nothing(),
    );
    assert_eq!(criteria.unreadable(), [Criterion::Time, Criterion::Kind]);
    assert!(criteria.has_unknown() && criteria.is_set() && !criteria.is_newer());
    assert_eq!((criteria.rule.time, criteria.rule.kind, criteria.rule.people.len()), (None, None, 1));

    let rule = AlbumRule { people: Vec::new(), favourites: true, ..criteria.rule.clone() };
    let changed = AlbumCriteria::from_json(&criteria.with(rule).to_json()).expect("criteria");
    assert_eq!(
        json_of(&changed),
        json!({
            "version": 1, "scope": "all", "people": [], "time": { "type": "season", "season": "summer" },
            "kind": "panorama", "weather": ["rain"], "indoors": false, "favourites": true,
        })
    );
    assert_eq!(changed.rule, AlbumRule { favourites: true, ..unset() });
}

#[test]
fn a_criterion_that_says_nothing_is_not_an_unknown_one() {
    let rule = json!({ "version": 1, "scope": "all", "weather": [], "indoors": false, "near": null, "within": {} });
    let criteria = told(rule, nothing());
    assert!(!criteria.has_unknown() && !criteria.is_set());
}

#[test]
fn what_is_gone_is_taken_out() {
    let album = Uuid::now_v7();
    let criteria = told(
        json!({
            "version": 1, "scope": "all", "people": [ANNA, BEN], "withoutPeople": [BEN], "places": [1, 2],
            "withoutPlaces": [2], "albums": [album],
        }),
        json!({ "people": [BEN], "places": [2], "albums": [album] }),
    );
    assert!(criteria.lacks_something);
    let left = json_of(&criteria);
    assert_eq!((&left["people"], &left["withoutPeople"]), (&json!([ANNA]), &json!([])));
    assert_eq!((&left["places"], &left["withoutPlaces"], &left["albums"]), (&json!([1]), &json!([]), &json!([])));
}

#[test]
fn a_later_form_of_the_rule_is_told_apart() {
    assert!(told(json!({ "version": 2, "all": [] }), nothing()).is_newer());
    assert!(told(json!({ "version": 3, "scope": "all", "collection": "raw" }), nothing()).is_newer());
    assert!(told(json!({ "version": 4, "scope": "all", "rating": 3 }), nothing()).is_newer());
    assert!(
        told(json!({ "version": 1, "scope": "all", "collection": "raw" }), nothing()).is_newer(),
        "nobody writes that"
    );
    assert!(told(json!({}), nothing()).is_newer());
    assert_eq!(AlbumCriteria::from_json("[]"), None);
}

#[test]
fn a_rule_is_in_the_later_form_only_with_a_collection() {
    let with = |collection| AlbumRule { collection, ..unset() };
    let criteria = AlbumCriteria::default().with(with(Some(PhotoCollection::Raw)));
    assert!(criteria.is_set() && !criteria.is_newer() && !criteria.has_unknown());
    let written = json_of(&criteria);
    assert_eq!((&written["version"], &written["collection"]), (&json!(2), &json!("raw")));
    let told = told(written, nothing());
    assert_eq!((told.rule.collection, told.is_newer()), (Some(PhotoCollection::Raw), false));
    let other = AlbumRule { favourites: true, ..told.rule.clone() };
    assert_eq!(json_of(&told.clone().with(other))["version"], json!(2));

    let without = told.with(with(None));
    assert_eq!(json_of(&without), json_of(&AlbumCriteria::default()), "as a server from before collections wants it");
    assert!(!without.is_set() && !without.is_newer());
}

#[test]
fn a_collection_this_version_does_not_know_stays_until_another_takes_its_place() {
    let criteria = told(json!({ "version": 2, "scope": "all", "collection": "pets" }), nothing());
    assert_eq!((criteria.unreadable(), criteria.rule.collection), (vec![Criterion::Collection], None));
    assert!(criteria.is_set() && !criteria.is_newer() && !criteria.has_unknown());
    let favourites = criteria.clone().with(AlbumRule { favourites: true, ..criteria.rule.clone() });
    let left = json_of(&favourites);
    assert_eq!((&left["version"], &left["collection"], &left["favourites"]), (&json!(2), &json!("pets"), &json!(true)));

    let selfies = criteria.with(AlbumRule { collection: Some(PhotoCollection::Selfies), ..unset() });
    assert_eq!((selfies.unreadable(), &json_of(&selfies)["collection"]), (vec![], &json!("selfies")));
}

#[test]
fn a_rule_with_stars_or_keywords_is_in_the_third_form() {
    let keywords = || vec!["Strand".to_owned()];
    let raw = Some(PhotoCollection::Raw);
    let criteria = AlbumCriteria::default().with(AlbumRule { rating: Some(4), collection: raw, ..unset() });
    assert!(criteria.is_set() && !criteria.is_newer() && !criteria.has_unknown());
    assert_eq!(
        json_of(&criteria.clone().with(AlbumRule { keywords: keywords(), ..criteria.rule.clone() })),
        json_of(&AlbumCriteria::default().with(AlbumRule {
            rating: Some(4),
            keywords: keywords(),
            collection: raw,
            ..unset()
        })),
    );
    let without = criteria.with(AlbumRule { collection: raw, ..unset() });
    assert_eq!((&json_of(&without)["version"], json_of(&without).get("rating")), (&json!(2), None));
    let words = AlbumCriteria::default().with(AlbumRule { keywords: keywords(), ..unset() });
    let told = told(json_of(&words), nothing());
    assert_eq!((told.rule.keywords.clone(), told.rule.version, told.is_newer()), (keywords(), 3, false));
    assert_eq!(json_of(&told.with(unset())), json_of(&AlbumCriteria::default()), "as an older server wants it");
}

#[test]
fn a_rule_that_wants_all_keywords_or_no_stars_is_in_the_fourth_form() {
    let keywords = || vec!["Strand".to_owned(), "Zoo".to_owned()];
    let all = AlbumRule { keywords: keywords(), keywords_match: KeywordsMatch::All, ..unset() };
    let criteria = AlbumCriteria::default().with(all.clone());
    let json = json_of(&criteria);
    assert_eq!((&json["version"], &json["keywordsMatch"]), (&json!(4), &json!("all")));
    let read = told(json, nothing());
    assert!(!read.is_newer() && !read.has_unknown() && read.unreadable().is_empty());
    assert_eq!((read.rule.keywords_match, read.rule.version), (KeywordsMatch::All, 4));

    let any = json_of(&read.clone().with(AlbumRule { keywords_match: KeywordsMatch::Any, ..all.clone() }));
    assert_eq!((&any["version"], any.get("keywordsMatch")), (&json!(3), None), "which more servers know");
    let bare = read.with(AlbumRule { unrated: true, ..all });
    assert_eq!((&json_of(&bare)["version"], &json_of(&bare)["unrated"]), (&json!(4), &json!(true)));
    assert_eq!(json_of(&bare.with(unset())), json_of(&AlbumCriteria::default()));

    let later = told(
        json!({ "version": 5, "scope": "all", "keywords": ["Zoo"], "keywordsMatch": "most", "unrated": true }),
        nothing(),
    );
    assert_eq!((later.unreadable(), later.is_newer()), (vec![Criterion::Keywords], true));
}

fn signed_in(server: &TestServer, user: &User) -> (Library, Receiver<Event>, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.url, &user.username, PASSWORD, "test-host").expect("sign in");
    (library, events, directory)
}

fn listed(library: &Library, album: &str) -> Option<AlbumSummary> {
    library.albums().expect("albums").into_iter().find(|summary| summary.id == album)
}

fn of_year(year: i32) -> AlbumCriteria {
    AlbumCriteria::default().with(AlbumRule { time: Some(RuleTime::Year(RuleYear { year })), ..unset() })
}

#[test]
fn an_album_is_looked_at_made_and_changed() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (first, second) =
        (server.upload_taken(&anna, 1, "2023:05:01 12:00:00"), server.upload_taken(&anna, 2, "2024:05:01 12:00:00"));
    let later = server.upload_taken(&anna, 3, "2024:06:01 12:00:00");
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || library.timeline(&Scope::Library).expect("timeline").len() == 3);
    let ids = |keys: Vec<i64>| -> Vec<String> {
        keys.into_iter().map(|key| library.asset_id(key).expect("the photo")).collect()
    };

    let preview = library.preview_criteria(&of_year(2024)).expect("preview");
    assert_eq!((preview.count, ids(preview.newest)), (2, vec![later.to_string(), second.to_string()]));
    assert_eq!(library.preview_criteria(&of_year(1990)).expect("preview").count, 0);

    let album = library.create_smart_album("The year", &of_year(2024)).expect("create");
    let summary = listed(&library, &album).expect("the album");
    assert_eq!((summary.name.as_str(), summary.is_smart, summary.count), ("The year", true, 2));
    library.open_album(&album);
    let shown = || {
        let rows = library.timeline(&Scope::Album(album.clone())).expect("album");
        ids(rows.into_iter().map(|row| row.key).collect())
    };
    wait_until(&events, || shown().len() == 2);

    let criteria = library.album_criteria(&album).expect("criteria");
    assert_eq!(criteria.rule, of_year(2024).rule);
    library.set_album_criteria(&album, &of_year(2023), false).expect("change");
    wait_until(&events, || shown() == [first.to_string()]);
    assert_eq!(library.album_criteria(&album).expect("criteria").rule, of_year(2023).rule);
}

#[test]
fn others_see_what_new_criteria_match_only_once_the_user_accepts() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    server.upload_at(&anna, 1, 47.56, 7.59);
    let (library, _events, _directory) = signed_in(&server, &anna);
    let places = || library.rule_choices(&unset()).expect("choices").places;
    // The server finds them after an upload in its own time.
    eventually(|| !places().is_empty());
    let place = places()[0].id;
    let album = library.create_smart_album("The year", &of_year(2024)).expect("create");
    server.share_album(&anna, album.parse().expect("id"), &ben, AlbumMemberRole::Viewer);

    let refused = library.set_album_criteria(&album, &of_year(2023), false).expect_err("not accepted");
    assert_eq!(refused.kind(), ErrorKind::FuturePhotosNotAccepted);
    let without = AlbumCriteria::default().with(AlbumRule { without_places: vec![place], ..of_year(2023).rule });
    let refused = library.set_album_criteria(&album, &without, true).expect_err("it leaves a place out");
    assert_eq!(refused.kind(), ErrorKind::AlbumNotShareable);
    library.set_album_criteria(&album, &of_year(2023), true).expect("accepted");

    let (theirs, events, _their_directory) = signed_in(&server, &ben);
    wait_until(&events, || listed(&theirs, &album).is_some());
    assert_eq!(theirs.album_criteria(&album).expect_err("not theirs").kind(), ErrorKind::AlbumForbidden);
}

#[test]
fn tells_what_there_is_to_choose() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let photos = [server.upload_at(&anna, 1, 47.56, 7.59), server.upload(&anna, 2), server.upload(&anna, 3)];
    let people = server.find_people(
        &anna,
        false,
        &[(Some("Mia"), &photos[..1]), (None, &photos[1..2]), (Some("Mia"), &photos[2..])],
    );
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || library.people().expect("people").len() == 3);
    eventually(|| !library.rule_choices(&unset()).expect("choices").places.is_empty());

    let choices = library.rule_choices(&unset()).expect("choices");
    let names = |choices: &super::RuleChoices| -> Vec<String> {
        choices.people.iter().map(|person| person.name.clone()).collect()
    };
    assert_eq!(names(&choices), ["Mia"], "one of the name stands for both");
    assert_eq!(choices.places.iter().map(|place| place.place.city.as_str()).collect::<Vec<_>>(), ["Basel"]);
    let users: Vec<&str> = choices.users.iter().map(|user| user.id.as_str()).collect();
    assert!(users.contains(&ben.id.to_string().as_str()) && users.len() == 2, "{users:?}");

    let give = |photos: &[Uuid], keyword: &str| {
        let (add, remove) = (vec![keyword.to_owned()], Vec::new());
        let change = KeywordChange { asset_ids: photos.to_vec(), add, remove };
        assert_eq!(server.command(&anna, Command::ChangeKeywords(change)), 200);
    };
    give(&photos[..1], "Berge");
    give(&photos, "Strand");
    let words = |keywords: &[&str]| {
        let rule = AlbumRule { keywords: keywords.iter().map(ToString::to_string).collect(), ..unset() };
        library.rule_choices(&rule).expect("choices").keywords
    };
    wait_until(&events, || words(&[]) == ["Strand", "Berge"]);
    assert_eq!(words(&["Wald", "BERGE"]), ["Wald", "BERGE", "Strand"], "those of the rule as it spells them");

    let camera = RuleCamera { make: None, model: "D1".to_owned() };
    let rule = AlbumRule {
        people: vec![people[2]],
        without_people: vec![people[1]],
        cameras: vec![camera.clone()],
        ..unset()
    };
    let choices = library.rule_choices(&rule).expect("choices");
    assert_eq!(names(&choices), ["Mia", ""], "to take out again");
    assert_eq!((choices.people[0].id.clone(), choices.cameras), (people[2].to_string(), vec![camera]));

    let gone = AlbumCriteria::default().with(AlbumRule { people: vec![Uuid::now_v7()], ..unset() });
    assert_eq!(library.create_smart_album("Who", &gone).expect_err("nobody").kind(), ErrorKind::CriteriaGone);
}
