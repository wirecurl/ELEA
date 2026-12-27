//! What the user's smart albums fill themselves with. Only the server knows what meets the criteria, so nothing here is
//! queued.

use std::collections::HashSet;

use elea_protocol::{
    ALBUM_RULE_VERSION, AlbumRule, COLLECTION_RULE_VERSION, Keyword, KeywordsMatch, LABEL_RULE_VERSION, RuleCamera,
    RuleDates, RuleGone, STRICT_LABEL_RULE_VERSION, TimelineScope,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::Date;
use uuid::Uuid;

use crate::backend::elea_id;
use crate::model::{Person, PersonSummary, RulePlace};
use crate::{Error, Library, LibraryFilter, Result};

const VERSION: &str = "version";
const COLLECTION: &str = "collection";
const RATING: &str = "rating";
const UNRATED: &str = "unrated";
const KEYWORDS: &str = "keywords";
const KEYWORDS_MATCH: &str = "keywordsMatch";

/// The parts of a rule that change on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criterion {
    Scope,
    People,
    WithoutPeople,
    Time,
    Places,
    WithoutPlaces,
    Kind,
    Favourites,
    Cameras,
    Contributors,
    Albums,
    Collection,
    Rating,
    Keywords,
}

impl Criterion {
    const ALL: [Self; 14] = [
        Self::Scope,
        Self::People,
        Self::WithoutPeople,
        Self::Time,
        Self::Places,
        Self::WithoutPlaces,
        Self::Kind,
        Self::Favourites,
        Self::Cameras,
        Self::Contributors,
        Self::Albums,
        Self::Collection,
        Self::Rating,
        Self::Keywords,
    ];

    /// As the server calls what belongs to it.
    fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Scope => &["scope"],
            Self::People => &["people", "peopleMatch"],
            Self::WithoutPeople => &["withoutPeople"],
            Self::Time => &["time"],
            Self::Places => &["places"],
            Self::WithoutPlaces => &["withoutPlaces"],
            Self::Kind => &["kind"],
            Self::Favourites => &["favourites"],
            Self::Cameras => &["cameras"],
            Self::Contributors => &["contributors"],
            Self::Albums => &["albums"],
            Self::Collection => &[COLLECTION],
            Self::Rating => &[RATING, UNRATED],
            Self::Keywords => &[KEYWORDS, KEYWORDS_MATCH],
        }
    }
}

/// The criteria of a smart album as the server has them, also those this version does not know, which stay as they are.
#[derive(Debug, Clone, PartialEq)]
pub struct AlbumCriteria {
    /// What the server is told.
    json: Map<String, Value>,
    /// As far as this version reads them, without what is gone.
    pub rule: AlbumRule,
    /// Whether they named somebody or something that is gone, or that the user does not see any more.
    pub lacks_something: bool,
}

impl Default for AlbumCriteria {
    /// Where a new album begins.
    fn default() -> Self {
        let rule = unset();
        Self { json: written(&rule), rule, lacks_something: false }
    }
}

impl AlbumCriteria {
    /// The criteria [`AlbumCriteria::to_json`] wrote.
    #[must_use]
    pub fn from_json(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok().map(|json| Self::told(json, &RuleGone::default()))
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        Value::Object(self.json.clone()).to_string()
    }

    fn told(json: Map<String, Value>, gone: &RuleGone) -> Self {
        let mut readable = written(&unset());
        for (key, value) in &json {
            if key != VERSION && is_known(key) && reads(key, value) {
                readable.insert(key.clone(), value.clone());
            }
        }
        // Each of its parts was read before.
        let rule = serde_json::from_value(Value::Object(readable)).map_or_else(|_| unset(), in_its_version);
        let mut left = rule.clone();
        left.people.retain(|person| !gone.people.contains(person));
        left.without_people.retain(|person| !gone.people.contains(person));
        left.places.retain(|place| !gone.places.contains(place));
        left.without_places.retain(|place| !gone.places.contains(place));
        left.albums.retain(|album| !gone.albums.contains(album));
        let told = Self { json, rule, lacks_something: *gone != RuleGone::default() };
        told.with(left)
    }

    /// The same with another rule.
    #[must_use]
    pub fn with(mut self, rule: AlbumRule) -> Self {
        let rule = in_its_version(rule);
        // Written only where they are set, as a server from before them refuses them.
        for (key, was_set) in [
            (COLLECTION, self.rule.collection.is_some()),
            (RATING, self.rule.rating.is_some()),
            (UNRATED, self.rule.unrated),
            (KEYWORDS, !self.rule.keywords.is_empty()),
            (KEYWORDS_MATCH, self.rule.keywords_match == KeywordsMatch::All),
        ] {
            if was_set {
                self.json.remove(key);
            }
        }
        let before = written(&AlbumRule {
            collection: None,
            rating: None,
            unrated: false,
            keywords: Vec::new(),
            keywords_match: KeywordsMatch::Any,
            ..self.rule
        });
        let changed = written(&rule).into_iter().filter(|(key, value)| before.get(key) != Some(value));
        self.json.extend(changed);
        self.rule = rule;
        self
    }

    /// Those that say something this version cannot read; the rule has nothing of them.
    #[must_use]
    pub fn unreadable(&self) -> Vec<Criterion> {
        let is_unreadable = |key: &str| self.json.get(key).is_some_and(|value| !reads(key, value));
        Criterion::ALL.into_iter().filter(|criterion| criterion.keys().iter().any(|key| is_unreadable(key))).collect()
    }

    /// Whether there are any this version has never heard of.
    #[must_use]
    pub fn has_unknown(&self) -> bool {
        self.json.iter().any(|(key, value)| !is_known(key) && says_something(value))
    }

    /// Whether they are in a form that came after this version, which must not touch them.
    #[must_use]
    pub fn is_newer(&self) -> bool {
        let has = |key: &str| self.json.get(key).is_some_and(says_something);
        let is_strict = has(UNRATED) || self.json.get(KEYWORDS_MATCH).is_some_and(|with| with != "any");
        let version = if is_strict {
            STRICT_LABEL_RULE_VERSION
        } else if has(RATING) || has(KEYWORDS) {
            LABEL_RULE_VERSION
        } else if has(COLLECTION) {
            COLLECTION_RULE_VERSION
        } else {
            ALBUM_RULE_VERSION
        };
        self.json.get(VERSION) != Some(&json!(version))
    }

    /// Whether there is any; no album can be without.
    #[must_use]
    pub fn is_set(&self) -> bool {
        let none = AlbumRule { people_match: self.rule.people_match, ..unset() };
        self.rule != none || self.has_unknown() || !self.unreadable().is_empty()
    }
}

fn unset() -> AlbumRule {
    AlbumRule {
        version: ALBUM_RULE_VERSION,
        scope: TimelineScope::All,
        people: Vec::new(),
        people_match: elea_protocol::PeopleMatch::All,
        without_people: Vec::new(),
        time: None,
        places: Vec::new(),
        without_places: Vec::new(),
        kind: None,
        favourites: false,
        cameras: Vec::new(),
        contributors: Vec::new(),
        albums: Vec::new(),
        collection: None,
        rating: None,
        unrated: false,
        keywords: Vec::new(),
        keywords_match: KeywordsMatch::Any,
    }
}

/// In the first version that has all of it, so that whoever can reads it.
fn in_its_version(rule: AlbumRule) -> AlbumRule {
    AlbumRule { version: rule.needed_version(), ..rule }
}

fn is_known(key: &str) -> bool {
    key == VERSION || Criterion::ALL.iter().any(|criterion| criterion.keys().contains(&key))
}

fn written(rule: &AlbumRule) -> Map<String, Value> {
    match serde_json::to_value(rule) {
        Ok(Value::Object(fields)) => fields,
        // A struct of plain fields is always an object.
        _ => Map::new(),
    }
}

fn reads(key: &str, value: &Value) -> bool {
    let mut rule = written(&unset());
    rule.insert(key.to_owned(), value.clone());
    serde_json::from_value::<AlbumRule>(Value::Object(rule)).is_ok()
}

/// Whether the value of a criterion is another than one that is not set has.
fn says_something(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Array(entries) => !entries.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
        _ => true,
    }
}

/// From the first to the last day, as Julian days; one of them may be missing.
pub fn rule_dates(first: Option<i32>, last: Option<i32>) -> Result<RuleDates> {
    let day = |day: Option<i32>| day.map(Date::from_julian_day).transpose().map_err(|_| Error::InvalidDay);
    Ok(RuleDates { from: day(first)?, to: day(last)? })
}

/// The first and the last day as [`rule_dates`] takes them.
#[must_use]
pub fn rule_days(dates: RuleDates) -> (Option<i32>, Option<i32>) {
    (dates.from.map(Date::to_julian_day), dates.to.map(Date::to_julian_day))
}

/// What a rule can name beside albums.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleChoices {
    /// Of both libraries: those with a name who are not hidden, each name once, since somebody of the same name in both
    /// is one person to a rule, and whoever the rule named already.
    pub people: Vec<PersonSummary>,
    /// The one with the most photos first.
    pub places: Vec<RulePlace>,
    /// Likewise, and those the rule named already.
    pub cameras: Vec<RuleCamera>,
    pub users: Vec<Person>,
    /// Those the rule named as it spells them, then the others, the usual ones first.
    pub keywords: Vec<String>,
}

/// What a smart album would show now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CriteriaPreview {
    pub count: u32,
    /// The keys of the newest of them, as far as the library has them already.
    pub newest: Vec<i64>,
}

/// As much of the answer to a preview as the library needs.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewAnswer {
    pub asset_count: u32,
    pub assets: Vec<PreviewAsset>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewAsset {
    pub id: Uuid,
}

/// The criteria of an album, whatever version of the rule they are in.
#[derive(Debug, Deserialize)]
pub(crate) struct CriteriaAnswer {
    pub rule: Map<String, Value>,
    pub gone: RuleGone,
}

impl CriteriaAnswer {
    /// Whether they leave people or places out.
    pub fn leaves_out(&self) -> bool {
        ["withoutPeople", "withoutPlaces"].iter().any(|key| self.rule.get(*key).is_some_and(says_something))
    }
}

impl Library {
    /// The criteria of one of the user's smart albums. Blocks, like everything here; call it from a worker thread.
    pub fn album_criteria(&self, album: &str) -> Result<AlbumCriteria> {
        let client = self.elea()?;
        let answer = self.inner.runtime.block_on(client.album_criteria(elea_id(album)?));
        let CriteriaAnswer { rule, gone } = self.inner.noting(&client, answer)?;
        Ok(AlbumCriteria::told(rule, &gone))
    }

    pub fn rule_choices(&self, rule: &AlbumRule) -> Result<RuleChoices> {
        let client = self.elea()?;
        let found =
            self.inner.runtime.block_on(async { tokio::try_join!(client.places(), client.cameras(), client.users()) });
        let (places, cameras, users) = self.inner.noting(&client, found)?;
        let mut people = self.inner.store.people(LibraryFilter::All)?;
        let is_named = |person: &PersonSummary| {
            Uuid::parse_str(&person.id).is_ok_and(|id| rule.people.contains(&id) || rule.without_people.contains(&id))
        };
        let mut names: HashSet<String> =
            people.iter().filter(|person| is_named(person)).map(|person| person.name.clone()).collect();
        names.insert(String::new());
        people.retain(|person| is_named(person) || (!person.hidden && names.insert(person.name.clone())));
        let mut cameras: Vec<RuleCamera> = cameras.into_iter().map(|summary| summary.camera).collect();
        let others = rule.cameras.iter().filter(|camera| !cameras.contains(camera)).cloned().collect::<Vec<_>>();
        cameras.extend(others);
        let key = |keyword: &String| Keyword::new(keyword).map(|keyword| keyword.key);
        let taken: HashSet<_> = rule.keywords.iter().map(key).collect();
        let mut keywords = rule.keywords.clone();
        keywords.extend(self.inner.store.keywords()?.into_iter().filter(|keyword| !taken.contains(&key(keyword))));
        Ok(RuleChoices {
            people,
            places: places.into_iter().map(RulePlace::from).collect(),
            cameras,
            users: users.into_iter().map(|user| Person { id: user.id.to_string(), name: user.name }).collect(),
            keywords,
        })
    }

    pub fn preview_criteria(&self, criteria: &AlbumCriteria) -> Result<CriteriaPreview> {
        let client = self.elea()?;
        let answer = self.inner.runtime.block_on(client.preview_album(&criteria.json));
        let PreviewAnswer { asset_count, assets } = self.inner.noting(&client, answer)?;
        let ids: Vec<String> = assets.into_iter().map(|asset| asset.id.to_string()).collect();
        Ok(CriteriaPreview { count: asset_count, newest: self.inner.store.keys_of(&ids)? })
    }

    /// Makes an album that fills itself and returns its id, once the library shows it.
    pub fn create_smart_album(&self, name: &str, criteria: &AlbumCriteria) -> Result<String> {
        let album = Uuid::now_v7();
        self.arrange(async |client| {
            let command = json!({ "type": "createSmartAlbum", "albumId": album, "name": name, "rule": criteria.json });
            client.command(&json!({ "id": Uuid::now_v7(), "command": command })).await
        })?;
        Ok(album.to_string())
    }

    /// Gives a smart album of the user's other criteria. When others see it, the user has to have accepted that they
    /// see whatever meets those, now and later.
    pub fn set_album_criteria(&self, album: &str, criteria: &AlbumCriteria, accepts_future_photos: bool) -> Result<()> {
        let id = elea_id(album)?;
        self.arrange(async |client| {
            let command = json!({
                "type": "setAlbumRule", "albumId": id, "rule": criteria.json,
                "acceptsFuturePhotos": accepts_future_photos,
            });
            client.command(&json!({ "id": Uuid::now_v7(), "command": command })).await
        })?;
        // The list of albums need not tell that others are in it now.
        self.read_album(album);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
