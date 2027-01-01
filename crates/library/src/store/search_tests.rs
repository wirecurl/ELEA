use std::collections::HashMap;

use elea_protocol::{AssetKind, Collection, KeywordsMatch};
use serde::Deserialize;
use serde_json::{Value, json};
use time::{Date, Month};
use uuid::Uuid;

use super::mirror::tests::Household;
use crate::changes::Change;
use crate::search::{PhotoSearch, SearchFilters};
use crate::{LibraryFilter, Scope};

fn scope(text: &str, filters: SearchFilters) -> Scope {
    Scope::Search(PhotoSearch { text: text.to_owned(), filters }.id())
}

fn stars(stars: u8) -> SearchFilters {
    SearchFilters { rating: Some(stars), ..SearchFilters::default() }
}

fn keywords(names: &[&str]) -> SearchFilters {
    SearchFilters { keywords: names.iter().map(|&name| name.to_owned()).collect(), ..SearchFilters::default() }
}

impl Household {
    fn searched(&self, scope: &Scope) -> Vec<i64> {
        // A search covers both libraries, whichever the timeline shows.
        let rows = self.store.timeline(scope, LibraryFilter::Personal, 0).expect("results");
        rows.iter().map(|row| row.key).collect()
    }

    /// Syncs photos with these fields, each taken a second after the one before, and returns their keys.
    fn taken<const N: usize>(&self, fields: [Value; N]) -> [i64; N] {
        let ids = fields.each_ref().map(|_| Uuid::now_v7());
        let assets: Vec<Value> = (0..)
            .zip(ids.iter().zip(fields))
            .map(|(second, (&id, fields))| {
                let mut asset = self.asset(id, false, self.anna);
                asset["capture"] = json!({
                    "local": format!("2024-05-01T12:00:{second:02}.000000000"), "offsetSeconds": 0, "source": "offset"
                });
                asset.as_object_mut().expect("an asset").extend(fields.as_object().expect("fields").clone());
                asset
            })
            .collect();
        self.sync(&json!({ "assets": assets }));
        ids.map(|id| self.key(id))
    }
}

#[derive(Deserialize)]
struct Cases {
    assets: Vec<CaseAsset>,
    stacks: Vec<CaseStack>,
    shown: Vec<Shown>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseAsset {
    name: String,
    taken: String,
    file: u32,
    library: Option<String>,
    by: Option<String>,
    rating: Option<u8>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    trashed: bool,
    stack: Option<String>,
}

#[derive(Deserialize)]
struct CaseStack {
    name: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Shown {
    assets: Vec<String>,
    rating: Option<u8>,
    #[serde(default)]
    unrated: bool,
    #[serde(default)]
    keywords: Vec<String>,
    keywords_match: Option<KeywordsMatch>,
    scope: Option<String>,
    #[serde(default)]
    archived: bool,
}

#[test]
fn stars_and_keywords_leave_what_they_do_on_the_server() {
    let cases: Cases = serde_json::from_str(include_str!("../../../protocol/label-cases.json")).expect("cases");
    let home = Household::new();
    let ids: HashMap<&str, Uuid> = cases.assets.iter().map(|asset| (asset.name.as_str(), Uuid::now_v7())).collect();
    let stacks: HashMap<&str, Uuid> = cases.stacks.iter().map(|stack| (stack.name.as_str(), Uuid::now_v7())).collect();
    let assets: Vec<Value> = cases
        .assets
        .iter()
        .map(|case| {
            let contributor = if case.by.as_deref() == Some("ben") { home.ben } else { home.anna };
            let mut asset = home.asset(ids[case.name.as_str()], case.library.as_deref() == Some("shared"), contributor);
            Household::set_file(&mut asset, &format!("{:064x}", case.file));
            let local = format!("{}T12:00:00.000000000", case.taken);
            asset["capture"] = json!({ "local": local, "offsetSeconds": 0, "source": "offset" });
            (asset["rating"], asset["keywords"]) = (json!(case.rating), json!(case.keywords));
            asset["archived"] = json!(case.archived);
            asset["stackId"] = json!(case.stack.as_deref().map(|name| stacks[name]));
            if case.trashed {
                (asset["trashedAt"], asset["trashedBy"]) = (json!("2024-06-02T00:00:00Z"), json!(home.anna));
            }
            asset
        })
        .collect();
    let bursts: Vec<Value> =
        cases.stacks.iter().map(|case| home.stack(stacks[case.name.as_str()], false, ids[case.key.as_str()])).collect();
    home.sync(&json!({ "assets": assets, "stacks": bursts }));

    let mut checked = 0;
    // The desktop searches neither the archive nor one library alone.
    for case in cases.shown.into_iter().filter(|case| !case.archived && case.scope.is_none()) {
        let filters = SearchFilters {
            collection: None,
            rating: case.rating,
            unrated: case.unrated,
            keywords: case.keywords,
            keywords_match: case.keywords_match.unwrap_or(KeywordsMatch::All),
            ..SearchFilters::default()
        };
        let expected: Vec<i64> = case.assets.iter().map(|name| home.key(ids[name.as_str()])).collect();
        assert_eq!(home.searched(&scope("", filters.clone())), expected, "{filters:?}");
        checked += 1;
    }
    assert!(checked > 10, "{checked}");
}

#[derive(Deserialize)]
struct SearchCases {
    people: Vec<CasePerson>,
    assets: Vec<SearchedAsset>,
    stacks: Vec<CaseStack>,
    shown: Vec<SearchShown>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CasePerson {
    name: String,
    library: LibraryFilter,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the photo")]
struct SearchedAsset {
    name: String,
    taken: Option<String>,
    offset: Option<i32>,
    arrived: Option<String>,
    file: u32,
    library: Option<LibraryFilter>,
    by: Option<String>,
    kind: Option<String>,
    place: Option<String>,
    people: Vec<String>,
    favourite: bool,
    archived: bool,
    trashed: bool,
    hidden: bool,
    stack: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SearchShown {
    assets: Vec<String>,
    scope: LibraryFilter,
    archived: bool,
    favourites: bool,
    kind: Option<AssetKind>,
    place: Option<String>,
    people: Vec<String>,
    from: Option<Date>,
    to: Option<Date>,
}

const PLACES: [&str; 3] = ["Basel", "Lisbon", "Chur"];

/// Where the place stands among [`PLACES`], which is its id.
fn place_id(name: &str) -> u32 {
    (0..).zip(PLACES).find_map(|(id, place)| (place == name).then_some(id)).expect("a place")
}

#[test]
fn filters_leave_what_they_do_on_the_server() {
    let cases: SearchCases =
        serde_json::from_str(include_str!("../../../protocol/search-cases.json")).expect("the cases");
    let home = Household::new();
    let people: HashMap<&str, Uuid> =
        cases.people.iter().map(|person| (person.name.as_str(), Uuid::now_v7())).collect();
    let stacks: HashMap<&str, Uuid> = cases.stacks.iter().map(|stack| (stack.name.as_str(), Uuid::now_v7())).collect();
    let (mut ids, mut assets, mut faces, mut hidden) = (HashMap::new(), Vec::new(), Vec::new(), Vec::new());
    for case in &cases.assets {
        let is_shared = case.library == Some(LibraryFilter::Shared);
        let contributor = match case.by.as_deref() {
            None => home.anna,
            Some("ben") if is_shared => home.ben,
            // The sync brings nothing of the libraries of others.
            Some(_) => continue,
        };
        let id = Uuid::now_v7();
        let mut asset = home.asset(id, is_shared, contributor);
        Household::set_file(&mut asset, &format!("{:064x}", case.file));
        if let Some(taken) = &case.taken {
            let source = if case.offset.is_some() { "offset" } else { "local" };
            asset["capture"] =
                json!({ "local": format!("{taken}.000000000"), "offsetSeconds": case.offset, "source": source });
        }
        if let Some(arrived) = &case.arrived {
            asset["createdAt"] = json!(arrived);
        }
        if case.kind.as_deref() == Some("video") {
            (asset["kind"], asset["durationMs"]) = (json!("video"), json!(1000));
        }
        asset["place"] = json!(case.place.as_deref().map(|name| json!({
            "id": place_id(name), "city": name, "region": null, "countryCode": "XX", "latitude": 1.0, "longitude": 2.0,
        })));
        (asset["favourite"], asset["archived"]) = (json!(case.favourite), json!(case.archived));
        asset["stackId"] = json!(case.stack.as_deref().map(|name| stacks[name]));
        if case.trashed {
            (asset["trashedAt"], asset["trashedBy"]) = (json!("2024-06-02T00:00:00Z"), json!(home.anna));
        }
        faces.extend(case.people.iter().map(|name| {
            json!({
                "id": Uuid::now_v7(), "assetId": id, "personId": people[name.as_str()], "left": 0.1, "top": 0.1,
                "width": 0.2, "height": 0.2,
            })
        }));
        if case.hidden {
            hidden.push(json!({ "kind": "asset", "id": id }));
        }
        ids.insert(case.name.as_str(), id);
        assets.push(asset);
    }
    let named: Vec<Value> = cases
        .people
        .iter()
        .map(|person| {
            let library = if person.library == LibraryFilter::Shared { home.shared } else { home.personal };
            json!({
                "id": people[person.name.as_str()], "libraryId": library, "name": person.name, "hidden": false,
                "coverFaceId": null,
            })
        })
        .collect();
    let bursts: Vec<Value> =
        cases.stacks.iter().map(|case| home.stack(stacks[case.name.as_str()], false, ids[case.key.as_str()])).collect();
    home.sync(&json!({ "assets": assets, "stacks": bursts, "people": named, "faces": faces }));
    home.sync(&json!({ "tombstones": hidden }));

    for case in cases.shown {
        let filters = SearchFilters {
            library: case.scope,
            archived: case.archived,
            favorites: case.favourites,
            kind: case.kind,
            place: case.place.as_deref().map(place_id),
            people: case.people.iter().map(|name| people[name.as_str()]).collect(),
            from: case.from,
            to: case.to,
            ..SearchFilters::default()
        };
        let expected: Vec<i64> = case.assets.iter().map(|name| home.key(ids[name.as_str()])).collect();
        assert_eq!(home.searched(&scope("", filters.clone())), expected, "{filters:?}");
    }
}

#[test]
fn a_search_without_a_text_goes_by_what_the_user_changed_and_needs_a_filter() {
    let home = Household::new();
    let [zoo, bare] = home.taken([json!({ "rating": 4, "keywords": ["Zoo"] }), json!({})]);
    home.store.rate(zoo, None).expect("rate");
    home.store.rate(bare, Some(5)).expect("rate");
    assert_eq!(home.searched(&scope("", stars(1))), [bare]);
    let unrated = SearchFilters { unrated: true, ..SearchFilters::default() };
    assert_eq!(home.searched(&scope("", unrated.clone())), [zoo]);
    assert_eq!(home.searched(&scope("", keywords(&["ZOO"]))), [zoo]);
    assert_eq!(home.searched(&scope("", SearchFilters { keywords: keywords(&["zoo"]).keywords, ..stars(1) })), [0; 0]);
    assert_eq!(home.searched(&scope("", SearchFilters::default())), [0; 0]);
}

#[test]
fn a_search_without_a_text_stays_within_its_collection() {
    let home = Household::new();
    let [_, moving, video] = home.taken([
        json!({ "rating": 5 }),
        json!({ "rating": 5, "livePhoto": true }),
        json!({ "kind": "video", "durationMs": 1000 }),
    ]);
    let within = |collection, filters| scope("", SearchFilters { collection: Some(collection), ..filters });
    assert_eq!(home.searched(&within(Collection::LivePhotos, stars(5))), [moving]);
    assert_eq!(home.searched(&within(Collection::Videos, SearchFilters::default())), [video]);
    assert_eq!(home.searched(&within(Collection::Videos, stars(1))), [0; 0]);
}

#[test]
fn what_no_longer_passes_leaves_the_results_of_the_server() {
    let home = Household::new();
    let photos = home.taken([0, 1, 2].map(|_| json!({ "rating": 4, "keywords": ["Zoo", "Käse"] })));
    let [first, second, third] = photos;
    let search = scope("sea", SearchFilters { keywords: keywords(&["käse"]).keywords, ..stars(3) });
    let Scope::Search(id) = &search else { unreachable!("a search") };
    let ids = home.store.asset_ids(&[second, third, first]).expect("ids");
    home.store.set_search_results(id, &ids, 0).expect("results");
    assert_eq!(home.searched(&search), [second, third, first], "as the server ranks them");
    home.store.rate(third, Some(2)).expect("rate");
    assert_eq!(home.searched(&search), [second, first]);
    home.store.enqueue(&[Change::Rate { ids: ids[..1].to_vec(), stars: None }]).expect("rate");
    assert_eq!(home.searched(&search), [first]);
}

#[test]
fn results_of_the_server_keep_to_every_filter() {
    let home = Household::new();
    let person = Uuid::now_v7();
    let (day, place) = (
        Date::from_calendar_date(2024, Month::May, 1).expect("a day"),
        |id: u32| json!({ "id": id, "city": "Neustadt", "region": null, "countryCode": "DE", "latitude": 1.0, "longitude": 2.0 }),
    );
    let [fits, other, archived] = home.taken([
        json!({ "kind": "video", "durationMs": 1000, "place": place(1), "favourite": true }),
        json!({ "place": place(2), "capture": {
            "local": "2024-04-30T23:59:59.000000000", "offsetSeconds": -7200, "source": "offset",
        } }),
        json!({ "archived": true }),
    ]);
    home.sync(&json!({
        "people": [{ "id": person, "libraryId": home.personal, "name": "Ada", "hidden": false, "coverFaceId": null }],
        "faces": [{
            "id": Uuid::now_v7(), "assetId": home.id(fits), "personId": person, "left": 0.1, "top": 0.1, "width": 0.2,
            "height": 0.2,
        }],
    }));
    let any = SearchFilters::default;
    for (filters, kept) in [
        (SearchFilters { library: LibraryFilter::Personal, ..any() }, vec![archived, other, fits]),
        (SearchFilters { library: LibraryFilter::Shared, ..any() }, vec![]),
        (SearchFilters { archived: true, ..any() }, vec![archived]),
        (SearchFilters { favorites: true, ..any() }, vec![fits]),
        (SearchFilters { kind: Some(AssetKind::Video), ..any() }, vec![fits]),
        (SearchFilters { place: Some(2), ..any() }, vec![other]),
        (SearchFilters { people: vec![person], ..any() }, vec![fits]),
        (SearchFilters { from: Some(day), archived: true, ..any() }, vec![archived]),
        (SearchFilters { from: Some(day), to: Some(day), favorites: true, ..any() }, vec![fits]),
        (SearchFilters { to: day.previous_day(), ..any() }, vec![other]),
    ] {
        let search = scope("sea", filters.clone());
        let Scope::Search(id) = &search else { unreachable!("a search") };
        let ids = home.store.asset_ids(&[archived, other, fits]).expect("ids");
        home.store.set_search_results(id, &ids, 0).expect("results");
        assert_eq!(home.searched(&search), kept, "{filters:?}");
    }
}

#[test]
fn a_search_opens_a_stack_with_what_passes_of_it() {
    let home = Household::new();
    let burst = Uuid::now_v7();
    let [key, second, third] = home.taken([
        json!({ "stackId": burst }),
        json!({ "stackId": burst, "rating": 3 }),
        json!({ "stackId": burst, "rating": 5 }),
    ]);
    home.sync(&json!({ "stacks": [home.stack(burst, false, home.id(key))] }));
    let with_text = scope("sea", stars(3));
    let Scope::Search(id) = &with_text else { unreachable!("a search") };
    home.store.set_search_results(id, &home.store.asset_ids(&[third]).expect("ids"), 0).expect("results");
    for (search, shown) in [(scope("", stars(3)), second), (with_text, third)] {
        let rows = home.store.timeline(&search, LibraryFilter::All, 0).expect("results");
        assert_eq!(rows.iter().map(|row| (row.key, row.stack)).collect::<Vec<_>>(), [(shown, 2)]);
        let members = home.store.stack(&search, LibraryFilter::All, shown, 0).expect("stack");
        assert_eq!(members.iter().map(|member| member.asset.key).collect::<Vec<_>>(), [second, third]);
    }
}

#[test]
fn places_of_the_same_name_are_told_apart_and_count_what_shows() {
    let home = Household::new();
    let stack = Uuid::now_v7();
    let at = |id: u32, region: &str| {
        let german = (id == 1).then(|| json!({ "city": "München", "region": "Bayern" }));
        json!({ "id": id, "city": "Springfield", "region": region, "countryCode": "US", "latitude": 1.0, "longitude": 2.0, "de": german })
    };
    let [key, ..] = home.taken([
        json!({ "place": at(1, "Ohio"), "stackId": stack }),
        json!({ "place": at(1, "Ohio"), "stackId": stack }),
        json!({ "place": at(2, "Oregon") }),
        json!({ "place": at(2, "Oregon") }),
        json!({ "place": at(3, "Idaho"), "archived": true }),
        json!({ "place": at(4, "Maine"), "trashedAt": "2024-06-02T00:00:00Z", "trashedBy": home.anna }),
        json!({}),
    ]);
    home.sync(&json!({ "stacks": [home.stack(stack, false, home.id(key))] }));
    let mut shared = home.asset(Uuid::now_v7(), true, home.ben);
    shared["place"] = at(1, "Ohio");
    home.sync(&json!({ "assets": [shared] }));

    let places = |filter| {
        let places = home.store.search_places(filter).expect("places");
        places
            .into_iter()
            .map(|place| (place.id, place.names.region.unwrap_or_default(), place.count))
            .collect::<Vec<_>>()
    };
    assert_eq!(places(LibraryFilter::All), [(1, "Ohio".to_owned(), 2), (2, "Oregon".to_owned(), 2)]);
    assert_eq!(places(LibraryFilter::Personal), [(2, "Oregon".to_owned(), 2), (1, "Ohio".to_owned(), 1)]);
    assert_eq!(places(LibraryFilter::Shared), [(1, "Ohio".to_owned(), 1)]);
    let german = home.store.search_places(LibraryFilter::Shared).expect("places").remove(0).german;
    assert_eq!(german.map(|names| names.city).as_deref(), Some("München"));
}

#[test]
fn results_that_are_not_here_yet_are_counted_until_they_are() {
    let home = Household::new();
    let ((here, _), on_its_way) = (home.add(false, home.anna), Uuid::now_v7());
    home.store.set_search_results("sea", &[here.to_string(), on_its_way.to_string()], 0).expect("results");
    let unknown = |query| home.store.unknown_results(query).expect("count");
    assert_eq!((unknown("sea"), unknown("lake")), (1, 0));
    home.sync(&json!({ "assets": [home.asset(on_its_way, false, home.anna)] }));
    assert_eq!(unknown("sea"), 0);
    assert_eq!(home.searched(&Scope::Search("sea".to_owned())), [home.key(here), home.key(on_its_way)]);
}
