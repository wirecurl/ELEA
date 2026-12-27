//! The criteria of smart albums between the library and the app.

use elea_library::{
    AlbumCriteria, AlbumRule, AssetKind, Criterion, Error, KeywordsMatch, PeopleMatch, Result, RuleCamera, RuleSpan,
    RuleTime, RuleYear, SpanUnit, TimelineScope, collection_key, collection_with, rule_dates, rule_days,
};

use crate::{error_kind, ffi, in_language};

/// Between the maker and the model in what stands for a camera.
const BETWEEN: char = '\u{1f}';

impl From<AlbumCriteria> for ffi::AlbumCriteria {
    fn from(criteria: AlbumCriteria) -> Self {
        let (json, unreadable) = (criteria.to_json(), criteria.unreadable());
        let (has_unknown, newer) = (criteria.has_unknown(), criteria.is_newer());
        let rule = criteria.rule;
        let mut told = Self {
            json,
            lacks_something: criteria.lacks_something,
            has_unknown,
            newer,
            unreadable: unreadable.into_iter().map(Into::into).collect(),
            scope: match rule.scope {
                TimelineScope::All => ffi::RuleScope::All,
                TimelineScope::Personal => ffi::RuleScope::Personal,
                TimelineScope::Shared => ffi::RuleScope::Shared,
            },
            people: texts(&rule.people),
            any_person: rule.people_match == PeopleMatch::Any,
            without_people: texts(&rule.without_people),
            time: ffi::RuleTime::Any,
            year: 0,
            has_first_day: false,
            first_day: 0,
            has_last_day: false,
            last_day: 0,
            count: 0,
            in_months: true,
            places: texts(&rule.places),
            without_places: texts(&rule.without_places),
            kind: match rule.kind {
                None => ffi::RuleKind::Any,
                Some(AssetKind::Image) => ffi::RuleKind::Photos,
                Some(AssetKind::Video) => ffi::RuleKind::Videos,
            },
            favourites: rule.favourites,
            cameras: rule.cameras.iter().map(camera_key).collect(),
            contributors: texts(&rule.contributors),
            albums: texts(&rule.albums),
            collection: rule.collection.map(collection_key).unwrap_or_default(),
            stars: rule.rating.unwrap_or_default(),
            unrated: rule.unrated,
            keywords: rule.keywords,
            all_keywords: rule.keywords_match == KeywordsMatch::All,
        };
        match rule.time {
            None => {}
            Some(RuleTime::Year(RuleYear { year })) => (told.time, told.year) = (ffi::RuleTime::Year, year),
            Some(RuleTime::Dates(dates)) => {
                told.time = ffi::RuleTime::Dates;
                let (first, last) = rule_days(dates);
                (told.has_first_day, told.has_last_day) = (first.is_some(), last.is_some());
                (told.first_day, told.last_day) = (first.unwrap_or_default(), last.unwrap_or_default());
            }
            Some(RuleTime::Last(RuleSpan { count, unit })) => {
                (told.time, told.count, told.in_months) = (ffi::RuleTime::Last, count, unit == SpanUnit::Months);
            }
        }
        told
    }
}

impl TryFrom<&ffi::AlbumCriteria> for AlbumCriteria {
    type Error = Error;

    fn try_from(told: &ffi::AlbumCriteria) -> Result<Self> {
        // Written by the library, so what it cannot read is none.
        let criteria = Self::from_json(&told.json).ok_or(Error::Unsupported)?;
        let time = match told.time {
            ffi::RuleTime::Year => Some(RuleTime::Year(RuleYear { year: told.year })),
            ffi::RuleTime::Dates => Some(RuleTime::Dates(rule_dates(
                told.has_first_day.then_some(told.first_day),
                told.has_last_day.then_some(told.last_day),
            )?)),
            ffi::RuleTime::Last => {
                let unit = if told.in_months { SpanUnit::Months } else { SpanUnit::Days };
                Some(RuleTime::Last(RuleSpan { count: told.count, unit }))
            }
            _ => None,
        };
        let rule = AlbumRule {
            version: criteria.rule.version,
            scope: match told.scope {
                ffi::RuleScope::Personal => TimelineScope::Personal,
                ffi::RuleScope::Shared => TimelineScope::Shared,
                _ => TimelineScope::All,
            },
            people: ids(&told.people)?,
            people_match: if told.any_person { PeopleMatch::Any } else { PeopleMatch::All },
            without_people: ids(&told.without_people)?,
            time,
            places: ids(&told.places)?,
            without_places: ids(&told.without_places)?,
            kind: match told.kind {
                ffi::RuleKind::Photos => Some(AssetKind::Image),
                ffi::RuleKind::Videos => Some(AssetKind::Video),
                _ => None,
            },
            favourites: told.favourites,
            cameras: told.cameras.iter().map(|key| camera(key)).collect(),
            contributors: ids(&told.contributors)?,
            albums: ids(&told.albums)?,
            collection: match told.collection.as_str() {
                "" => None,
                key => Some(collection_with(key).ok_or(Error::Unsupported)?),
            },
            rating: Some(told.stars).filter(|&stars| stars > 0),
            unrated: told.unrated,
            keywords: told.keywords.clone(),
            // Of one it is the same, and any is what more servers and apps know.
            keywords_match: if told.all_keywords && told.keywords.len() > 1 {
                KeywordsMatch::All
            } else {
                KeywordsMatch::Any
            },
        };
        Ok(criteria.with(rule))
    }
}

impl From<Criterion> for ffi::Criterion {
    fn from(criterion: Criterion) -> Self {
        match criterion {
            Criterion::Scope => Self::Scope,
            Criterion::People => Self::People,
            Criterion::WithoutPeople => Self::WithoutPeople,
            Criterion::Time => Self::Time,
            Criterion::Places => Self::Places,
            Criterion::WithoutPlaces => Self::WithoutPlaces,
            Criterion::Kind => Self::Kind,
            Criterion::Favourites => Self::Favourites,
            Criterion::Cameras => Self::Cameras,
            Criterion::Contributors => Self::Contributors,
            Criterion::Albums => Self::Albums,
            Criterion::Collection => Self::Collection,
            Criterion::Rating => Self::Rating,
            Criterion::Keywords => Self::Keywords,
        }
    }
}

fn texts(ids: &[impl ToString]) -> Vec<String> {
    ids.iter().map(ToString::to_string).collect()
}

fn ids<T: std::str::FromStr>(texts: &[String]) -> Result<Vec<T>> {
    texts.iter().map(|text| text.parse().map_err(|_| Error::Unsupported)).collect()
}

fn camera_key(camera: &RuleCamera) -> String {
    match &camera.make {
        Some(make) => format!("{make}{BETWEEN}{}", camera.model),
        None => camera.model.clone(),
    }
}

fn camera(key: &str) -> RuleCamera {
    match key.split_once(BETWEEN) {
        Some((make, model)) => RuleCamera { make: Some(make.to_owned()), model: model.to_owned() },
        None => RuleCamera { make: None, model: key.to_owned() },
    }
}

pub(crate) fn new_criteria() -> ffi::AlbumCriteria {
    AlbumCriteria::default().into()
}

pub(crate) fn criteria_are_set(criteria: &ffi::AlbumCriteria) -> bool {
    AlbumCriteria::try_from(criteria).is_ok_and(|criteria| criteria.is_set())
}

pub(crate) fn told(criteria: Result<AlbumCriteria>) -> ffi::CriteriaResult {
    let (error, message, criteria) = split(criteria);
    ffi::CriteriaResult { error, message, criteria: criteria.into() }
}

pub(crate) fn choices(found: Result<elea_library::RuleChoices>, german: bool) -> ffi::RuleChoices {
    let (error, message, found) = split(found);
    let place = |place: elea_library::RulePlace| {
        let (id, place) = (place.id.to_string(), place.place);
        let mut names = vec![place.city.clone()];
        names.extend(place.region.clone());
        if let Some(german) = &place.german {
            names.push(german.city.clone());
            names.extend(german.region.clone());
        }
        let (city, region) = in_language(place.german.filter(|_| german), (Some(place.city), place.region));
        ffi::RulePlace { id, city, region, country_code: place.country_code, names }
    };
    let camera = |camera: RuleCamera| ffi::RuleCamera {
        id: camera_key(&camera),
        make: camera.make.unwrap_or_default(),
        model: camera.model,
    };
    ffi::RuleChoices {
        error,
        message,
        people: found.people.into_iter().map(Into::into).collect(),
        places: found.places.into_iter().map(place).collect(),
        cameras: found.cameras.into_iter().map(camera).collect(),
        users: found.users.into_iter().map(|user| ffi::Person { id: user.id, name: user.name }).collect(),
        keywords: found.keywords,
    }
}

pub(crate) fn preview(preview: Result<elea_library::CriteriaPreview>) -> ffi::CriteriaPreview {
    let (error, message, preview) = split(preview);
    ffi::CriteriaPreview { error, message, count: preview.count, newest: preview.newest }
}

fn split<T: Default>(result: Result<T>) -> (ffi::ErrorKind, String, T) {
    match result {
        Ok(value) => (ffi::ErrorKind::None, String::new(), value),
        Err(error) => (error_kind(error.kind()), error.to_string(), T::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_survive_the_way_through_the_app() {
        let rules = [
            r#"{ "version": 1, "scope": "personal", "people": ["0199c2a4-0000-7000-8000-00000000000a"],
                "peopleMatch": "any", "withoutPlaces": [2950159], "kind": "video", "favourites": true,
                "time": { "type": "dates", "from": "2024-02-29", "to": null } }"#,
            r#"{ "version": 1, "scope": "shared", "time": { "type": "last", "count": 3, "unit": "days" },
                "cameras": [{ "make": "Canon", "model": "EOS R6" }, { "make": null, "model": "D1" }] }"#,
            r#"{ "version": 1, "scope": "all", "time": { "type": "year", "year": 1998 }, "kind": "panorama" }"#,
            r#"{ "version": 2, "scope": "all", "collection": "selfies" }"#,
            r#"{ "version": 3, "scope": "all", "rating": 4, "keywords": ["Strand", "Meer"] }"#,
            r#"{ "version": 4, "scope": "all", "unrated": true, "keywords": ["Strand", "Meer"], "keywordsMatch": "all" }"#,
        ];
        for rule in rules {
            let criteria = AlbumCriteria::from_json(rule).expect("criteria");
            let told = ffi::AlbumCriteria::from(criteria.clone());
            assert!(criteria_are_set(&told));
            assert_eq!(AlbumCriteria::try_from(&told).expect("as it was"), criteria);
        }
        assert!(!criteria_are_set(&new_criteria()));
    }

    #[test]
    fn what_the_app_changes_is_told() {
        let mut told = new_criteria();
        told.people = vec!["0199c2a4-0000-7000-8000-00000000000a".to_owned()];
        (told.time, told.has_last_day, told.last_day) = (ffi::RuleTime::Dates, true, 2_460_370);
        let criteria = AlbumCriteria::try_from(&told).expect("criteria");
        assert_eq!(criteria.rule.people.len(), 1);
        let Some(RuleTime::Dates(dates)) = criteria.rule.time else { panic!("days") };
        assert_eq!((dates.from, dates.to.map(|day| day.to_string())), (None, Some("2024-02-29".to_owned())));

        told.places = vec!["here".to_owned()];
        assert!(AlbumCriteria::try_from(&told).is_err());
    }

    #[test]
    fn stars_and_keywords_come_and_go() {
        let mut told = new_criteria();
        (told.stars, told.keywords) = (3, vec!["Strand".to_owned()]);
        let criteria = AlbumCriteria::try_from(&told).expect("criteria");
        assert_eq!((criteria.rule.rating, criteria.rule.version, criteria.is_set()), (Some(3), 3, true));
        let mut told = ffi::AlbumCriteria::from(criteria);
        assert_eq!((told.stars, told.keywords.len(), told.newer), (3, 1, false));
        (told.stars, told.keywords) = (0, Vec::new());
        let criteria = AlbumCriteria::try_from(&told).expect("criteria");
        assert_eq!((criteria.rule.rating, criteria.rule.version, criteria.is_set()), (None, 1, false));
    }

    #[test]
    fn a_collection_comes_and_goes() {
        let mut told = new_criteria();
        told.collection = "livePhotos".to_owned();
        let criteria = AlbumCriteria::try_from(&told).expect("criteria");
        assert_eq!((criteria.rule.version, criteria.is_set()), (2, true));

        let mut told = ffi::AlbumCriteria::from(criteria);
        assert_eq!(told.collection, "livePhotos");
        told.collection.clear();
        let criteria = AlbumCriteria::try_from(&told).expect("criteria");
        assert_eq!((criteria.rule.version, criteria.is_set()), (1, false));

        told.collection = "pets".to_owned();
        assert!(AlbumCriteria::try_from(&told).is_err());
    }
}
