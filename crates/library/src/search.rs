//! What photos are searched for: words, which the server looks for, and filters, which the store applies as well.

use std::collections::{BTreeSet, HashSet};

use elea_protocol::{AssetKind, Collection, KeywordsMatch, SearchResults};
use serde::{Deserialize, Serialize};
use time::Date;
use uuid::Uuid;

use crate::model::LibraryFilter;
use crate::store::keyword_key;

/// The most results the server gives at a time.
const PAGE: u32 = 500;
/// How often results are asked for anew when they changed between two pages.
const TRIES: u32 = 3;

/// What photos are searched for. Without a text it finds whatever passes the filters, the newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhotoSearch {
    pub text: String,
    pub filters: SearchFilters,
}

/// Narrows a search. As text it tells the results of a search from those of others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchFilters {
    #[serde(skip_serializing_if = "is_default")]
    pub library: LibraryFilter,
    /// What is in the archive instead of what the timeline shows.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub favorites: bool,
    /// Only photos or only videos.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<AssetKind>,
    /// Only what was taken at the place with this GeoNames id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<u32>,
    /// Only what shows all of them; the server takes up to 10.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Uuid>,
    /// The first and the last day, by the clock where it was taken. What has no time counts by when it arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Date>,
    /// Only what belongs to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    /// At least so many stars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    /// No stars, which leaves `rating` out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unrated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    pub keywords_match: KeywordsMatch,
}

impl Default for SearchFilters {
    fn default() -> Self {
        Self {
            library: LibraryFilter::All,
            archived: false,
            favorites: false,
            kind: None,
            place: None,
            people: Vec::new(),
            from: None,
            to: None,
            collection: None,
            rating: None,
            unrated: false,
            keywords: Vec::new(),
            keywords_match: KeywordsMatch::All,
        }
    }
}

impl SearchFilters {
    fn is_set(&self) -> bool {
        // How several keywords match says nothing without any.
        let any = Self { keywords_match: self.keywords_match, ..Self::default() };
        *self != any
    }

    /// The condition on an asset `x` besides its library, collection, stars and keywords, each part of which begins
    /// with AND.
    pub(crate) fn facts(&self, x: &str) -> String {
        // Empty, so that the first one gets its AND too.
        let mut facts = vec![String::new()];
        if self.archived {
            facts.push(format!("{x}.visibility = 'archive'"));
        }
        if self.favorites {
            facts.push(format!("{x}.is_favorite = 1"));
        }
        if let Some(kind) = self.kind {
            facts.push(format!("{x}.is_video = {}", u8::from(kind == AssetKind::Video)));
        }
        if let Some(place) = self.place {
            facts.push(format!("{x}.place_id = {place}"));
        }
        let people: BTreeSet<Uuid> = self.people.iter().copied().collect();
        if !people.is_empty() {
            let ids: Vec<String> = people.iter().map(|id| format!("'{id}'")).collect();
            facts.push(format!(
                "{x}.id IN (SELECT asset_id FROM faces WHERE person_id IN ({}) GROUP BY asset_id
                    HAVING COUNT(DISTINCT person_id) = {})",
                ids.join(", "),
                ids.len(),
            ));
        }
        let midnight = |day: Date| day.midnight().assume_utc().unix_timestamp();
        if let Some(from) = self.from {
            facts.push(format!("{x}.taken_at + {x}.utc_offset >= {}", midnight(from)));
        }
        if let Some(after) = self.to.and_then(Date::next_day) {
            facts.push(format!("{x}.taken_at + {x}.utc_offset < {}", midnight(after)));
        }
        facts.join(" AND ")
    }

    /// The keys of the keywords as a JSON list, the `:keywords` of [`Self::labels`].
    pub(crate) fn keyword_keys(&self) -> Option<String> {
        let keys = self.keywords.iter().map(|name| keyword_key(name));
        (!self.keywords.is_empty()).then(|| serde_json::Value::from_iter(keys).to_string())
    }

    /// The condition on the stars and keywords of an asset `x`, each part of which begins with AND.
    pub(crate) fn labels(&self, x: &str) -> String {
        let stars = match self.rating {
            Some(stars) => format!(" AND {x}.rating >= {stars}"),
            None if self.unrated => format!(" AND {x}.rating IS NULL"),
            None => String::new(),
        };
        if self.keywords.is_empty() {
            return stars;
        }
        let has = format!("EXISTS (SELECT 1 FROM json_each({x}.keywords) k WHERE keyword_key(k.value) = w.value)");
        let wanted = "SELECT 1 FROM json_each(:keywords) w WHERE";
        let keywords = match self.keywords_match {
            KeywordsMatch::All => format!("NOT EXISTS ({wanted} NOT {has})"),
            KeywordsMatch::Any => format!("EXISTS ({wanted} {has})"),
        };
        format!("{stars} AND {x}.keywords != '[]' AND {keywords}")
    }
}

impl PhotoSearch {
    /// Tells its results apart from those of others.
    #[must_use]
    pub fn id(&self) -> String {
        match serde_json::to_string(&self.filters) {
            // Nobody types a line break into a search, and JSON escapes it.
            Ok(filters) if self.filters.is_set() => format!("{filters}\n{}", self.text),
            _ => self.text.clone(),
        }
    }

    /// The search with this [`PhotoSearch::id`].
    #[must_use]
    pub fn with_id(id: &str) -> Self {
        let narrowed =
            id.split_once('\n').and_then(|(filters, text)| Some((serde_json::from_str(filters).ok()?, text)));
        match narrowed {
            Some((filters, text)) => Self { text: text.to_owned(), filters },
            None => Self { text: id.to_owned(), filters: SearchFilters::default() },
        }
    }

    /// The filters of a search without a text, which the store answers.
    pub(crate) fn filters_alone(id: &str) -> Option<SearchFilters> {
        let search = Self::with_id(id);
        (search.text.is_empty() && search.filters.is_set()).then_some(search.filters)
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The `wanted` best results, or all when there are fewer, as `ask` gives them from an offset up to a limit. All of them
/// are asked for, not only those that are new, since what was found before may have changed meanwhile. Each page begins
/// with the last result of the one before: when it does not, or there are more or fewer in all, results moved between the
/// two, and some could be missing or there twice. If that goes on, it is those that are sure.
pub(crate) async fn gather<E>(
    wanted: u32,
    ask: impl AsyncFn(u32, u32) -> Result<SearchResults, E>,
) -> Result<SearchResults, E> {
    let mut tries = 0;
    loop {
        let mut results = ask(0, wanted.min(PAGE)).await?;
        let goes_on = loop {
            let count = u32::try_from(results.assets.len()).unwrap_or(u32::MAX);
            let Some(last) = results.assets.last().map(|asset| asset.id) else { break true };
            if count >= wanted.min(results.total) {
                break true;
            }
            let page = ask(count - 1, (wanted - count + 1).min(PAGE)).await?;
            let known: HashSet<Uuid> = results.assets.iter().map(|asset| asset.id).collect();
            let mut assets = page.assets.into_iter();
            let begins = assets.next().is_some_and(|asset| asset.id == last);
            let new: Vec<_> = assets.collect();
            if !begins || page.total != results.total || new.iter().any(|asset| known.contains(&asset.id)) {
                break false;
            }
            if new.is_empty() {
                break true;
            }
            results.texts.extend(page.texts.into_iter().filter(|text| text.asset_id != last));
            results.assets.extend(new);
        };
        tries += 1;
        if goes_on || tries == TRIES {
            return Ok(results);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::convert::Infallible;

    use elea_protocol::{FoundText, TimelineAsset};
    use serde_json::json;
    use time::Month;

    use super::*;

    #[test]
    fn a_search_reads_as_it_was_written() {
        let plain = PhotoSearch { text: "beach".to_owned(), ..PhotoSearch::default() };
        assert_eq!(plain.id(), "beach");
        let filters = [
            SearchFilters { collection: Some(Collection::Selfies), ..SearchFilters::default() },
            SearchFilters { rating: Some(3), ..SearchFilters::default() },
            SearchFilters { library: LibraryFilter::Shared, ..SearchFilters::default() },
            SearchFilters { archived: true, ..SearchFilters::default() },
            SearchFilters {
                favorites: true,
                kind: Some(AssetKind::Video),
                place: Some(2_661_604),
                people: vec![Uuid::nil(), Uuid::max()],
                from: Date::from_calendar_date(2024, Month::May, 1).ok(),
                to: Date::from_calendar_date(2024, Month::May, 2).ok(),
                ..SearchFilters::default()
            },
            SearchFilters { unrated: true, ..SearchFilters::default() },
            SearchFilters {
                keywords: vec!["Zoo".to_owned(), "a\nb \"c\"".to_owned()],
                keywords_match: KeywordsMatch::Any,
                ..SearchFilters::default()
            },
        ];
        for text in ["", "beach", "{\"rating\":3}"] {
            for filters in filters.clone() {
                let search = PhotoSearch { text: text.to_owned(), filters };
                assert_eq!(PhotoSearch::with_id(&search.id()), search);
                assert_eq!(PhotoSearch::filters_alone(&search.id()).is_some(), text.is_empty());
            }
        }
    }

    #[test]
    fn what_holds_no_filters_is_a_text() {
        for id in ["", "beach", "pets\nbeach", "{\"collection\":\"pets\"}\nbeach", "{\"rating\":3}"] {
            assert_eq!(PhotoSearch::with_id(id), PhotoSearch { text: id.to_owned(), ..PhotoSearch::default() });
            assert_eq!(PhotoSearch::filters_alone(id), None);
        }
    }

    /// A server that finds these, after `change` from the second page on.
    struct Server<C> {
        found: RefCell<Vec<Uuid>>,
        asked: Cell<usize>,
        change: C,
    }

    impl<C: Fn(usize, &mut Vec<Uuid>)> Server<C> {
        fn new(count: usize, change: C) -> Self {
            let found = RefCell::new((0..count).map(|_| Uuid::now_v7()).collect());
            Self { found, asked: Cell::new(0), change }
        }

        fn page(&self, offset: u32, limit: u32) -> SearchResults {
            assert!((1..=PAGE).contains(&limit), "{limit}");
            (self.change)(self.asked.get(), &mut self.found.borrow_mut());
            self.asked.set(self.asked.get() + 1);
            let found = self.found.borrow();
            let page = found.iter().skip(offset.try_into().expect("small")).take(limit.try_into().expect("small"));
            let assets: Vec<TimelineAsset> = page.map(|&id| asset(id)).collect();
            let texts =
                assets.iter().map(|asset| FoundText { asset_id: asset.id, rows: Vec::new(), keyword: Vec::new() });
            SearchResults {
                total: found.len().try_into().expect("small"),
                texts: texts.collect(),
                assets,
                pictures: elea_protocol::PictureSearch::Searched,
            }
        }

        /// What `wanted` results are, and how often the server was asked for them.
        async fn gathered(&self, wanted: u32) -> (Vec<Uuid>, usize) {
            let results = gather(wanted, async |offset, limit| Ok::<_, Infallible>(self.page(offset, limit))).await;
            let results = results.unwrap_or_else(|never| match never {});
            let ids: Vec<Uuid> = results.assets.iter().map(|asset| asset.id).collect();
            assert_eq!(results.texts.iter().map(|text| text.asset_id).collect::<Vec<_>>(), ids, "each text once");
            (ids, self.asked.take())
        }

        fn first(&self, count: usize) -> Vec<Uuid> {
            self.found.borrow()[..count].to_vec()
        }
    }

    fn asset(id: Uuid) -> TimelineAsset {
        let asset = json!({
            "id": id, "libraryId": id, "contributorId": id, "kind": "image", "aspectRatio": 1.0, "thumbhash": null,
            "capture": null, "durationMs": null, "favourite": false, "livePhoto": false, "raw": false, "stack": null,
        });
        serde_json::from_value(asset).expect("an asset")
    }

    #[tokio::test]
    async fn as_many_are_gathered_as_are_wanted_or_there() {
        let server = Server::new(1200, |_, _| {});
        for (wanted, count, asked) in [(10, 10, 1), (500, 500, 1), (501, 501, 2), (1200, 1200, 3), (5000, 1200, 3)] {
            assert_eq!(server.gathered(wanted).await, (server.first(count), asked), "{wanted}");
        }
        assert_eq!(Server::new(0, |_, _| {}).gathered(10).await, (vec![], 1));
    }

    #[tokio::test]
    async fn results_that_moved_between_two_pages_are_asked_for_anew() {
        type Change = (&'static str, fn(&mut Vec<Uuid>));
        let changes: [Change; 4] = [
            ("one came first", |found| found.insert(0, Uuid::now_v7())),
            ("one went", |found| found.truncate(999)),
            ("one of the first went", |found| {
                found.remove(3);
            }),
            ("two changed places", |found| found.swap(3, 700)),
        ];
        for (what, change) in changes {
            let server = Server::new(1000, |asked, found| {
                if asked == 1 {
                    change(found);
                }
            });
            let (found, asked) = server.gathered(900).await;
            assert_eq!((found, asked), (server.first(900), 4), "{what}");
        }
    }

    #[tokio::test]
    async fn of_results_that_never_rest_only_those_that_are_sure_are_kept() {
        let server = Server::new(1000, |asked, found| {
            if asked % 2 == 1 {
                found.insert(0, Uuid::now_v7());
            }
        });
        let (found, asked) = server.gathered(900).await;
        assert_eq!((found.len(), asked), (500, 6));
        assert_eq!(found.iter().collect::<HashSet<_>>().len(), 500);
    }

    #[tokio::test]
    async fn a_page_that_fails_fails_the_search() {
        let server = Server::new(1000, |_, _| {});
        let ask = async |offset, limit| if offset == 0 { Ok(server.page(offset, limit)) } else { Err("offline") };
        assert_eq!(gather(900, ask).await.map(drop), Err("offline"));
    }
}
