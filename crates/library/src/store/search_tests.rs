use std::collections::HashMap;

use elea_protocol::{Collection, KeywordsMatch};
use serde::Deserialize;
use serde_json::{Value, json};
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
        };
        let expected: Vec<i64> = case.assets.iter().map(|name| home.key(ids[name.as_str()])).collect();
        assert_eq!(home.searched(&scope("", filters.clone())), expected, "{filters:?}");
        checked += 1;
    }
    assert!(checked > 10, "{checked}");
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
