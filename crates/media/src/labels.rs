//! The stars and keywords that programs for sorting photos write into a file.

use std::collections::BTreeSet;

use elea_protocol::Keyword;
use serde_json::{Map, Value};

use crate::metadata::Tags;

/// The most keywords taken from a file.
const MAX_KEYWORDS: usize = 100;

/// What a file says of itself besides its facts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels {
    /// 1 to 5 stars.
    pub rating: Option<u8>,
    pub keywords: Vec<Keyword>,
}

impl Labels {
    /// From exiftool's JSON object for the file.
    #[must_use]
    pub fn of(raw: &Map<String, Value>) -> Self {
        let tags = Tags::new(raw);
        Self { rating: stars(&tags).filter(|&stars| stars > 0), keywords: keywords(&tags) }
    }
}

/// 1 to 5 stars, or 0 for none. A photo that was sorted out has -1, which are no stars either.
pub(crate) fn stars(tags: &Tags) -> Option<u8> {
    let rating = tags.number(&["XMP-xmp:Rating"]).or_else(|| tags.number(&["IFD0:Rating"]))?;
    (0..=5).rev().find(|stars| (f64::from(*stars) - rating.max(0.0)).abs() <= 0.5)
}

/// What the file is about, each keyword once as it is written first. Names it gives as those of people in the picture
/// are left out: they are no keywords, though some programs write them there as well.
fn keywords(tags: &Tags) -> Vec<Keyword> {
    let flat = ["XMP-dc:Subject", "IPTC:Keywords"].map(|key| tags.values(key));
    // Programs with a hierarchy write the levels among the flat ones too, so it counts only on its own.
    let levels = [("XMP-lr:HierarchicalSubject", '|'), ("XMP-digiKam:TagsList", '/')]
        .map(|(key, separator)| (tags.values(key), separator));
    let words: Vec<String> = if let Some(flat) = flat.into_iter().find(|words| !words.is_empty()) {
        flat.iter().filter_map(text).collect()
    } else if let Some((paths, separator)) = levels.into_iter().find(|(paths, _)| !paths.is_empty()) {
        paths.iter().filter_map(text).filter_map(|path| path.rsplit(separator).next().map(str::to_owned)).collect()
    } else {
        Vec::new()
    };
    let mut known = people(tags);
    let mut keywords: Vec<Keyword> = words.iter().filter_map(|word| Keyword::new(word)).collect();
    keywords.retain(|keyword| known.insert(keyword.key.clone()));
    keywords.truncate(MAX_KEYWORDS);
    keywords
}

/// The names of the people in the picture, as keywords are compared.
fn people(tags: &Tags) -> BTreeSet<String> {
    let (regions, kinds) = (tags.values("XMP-mwg-rs:RegionName"), tags.values("XMP-mwg-rs:RegionType"));
    // The two lists belong together only while each region has both.
    let is_face = |at: usize| regions.len() != kinds.len() || kinds[at].as_str() == Some("Face");
    let faces = regions.iter().enumerate().filter(|(at, _)| is_face(*at)).map(|(_, name)| name);
    let named =
        ["XMP-iptcExt:PersonInImage", "XMP-MP:RegionPersonDisplayName"].into_iter().flat_map(|key| tags.values(key));
    faces.chain(named).filter_map(text).filter_map(|name| Keyword::new(&name)).map(|name| name.key).collect()
}

/// A value of a list as text: exiftool prints words that look like a number or a truth value as one.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::MAX_KEYWORD;
    use serde_json::{Value, json};

    use super::*;

    fn read<T>(tags: &Value, read: impl FnOnce(&Tags) -> T) -> T {
        read(&Tags::new(tags.as_object().expect("an object")))
    }

    fn names(tags: &Value) -> Vec<String> {
        read(tags, keywords).into_iter().map(|keyword| keyword.name).collect()
    }

    #[test]
    fn only_one_to_five_stars_are_a_rating() {
        let rating = |tags: &Value| Labels::of(tags.as_object().expect("an object")).rating;
        for (tags, expected) in [
            (json!({}), None),
            (json!({ "XMP-xmp:Rating": 4 }), Some(4)),
            (json!({ "XMP-xmp:Rating": "5" }), Some(5)),
            (json!({ "XMP-xmp:Rating": 2.6 }), Some(3)),
            (json!({ "XMP-xmp:Rating": 0 }), None),
            (json!({ "XMP-xmp:Rating": -1 }), None),
            (json!({ "XMP-xmp:Rating": 99 }), None),
            (json!({ "XMP-xmp:Rating": "good" }), None),
            (json!({ "IFD0:Rating": 3 }), Some(3)),
            (json!({ "IFD0:Rating": 3, "XMP-xmp:Rating": 1 }), Some(1)),
            (json!({ "IFD0:Rating": 3, "XMP-xmp:Rating": 0 }), None),
            (json!({ "ItemList:Rating": 1, "Microsoft:RatingPercent": 99 }), None),
        ] {
            assert_eq!(rating(&tags), expected, "{tags}");
        }
    }

    #[test]
    fn keywords_are_taken_once_as_they_are_written_first() {
        assert_eq!(names(&json!({ "XMP-dc:Subject": "Strand" })), ["Strand"], "exiftool prints one without a list");
        let written =
            json!({ "XMP-dc:Subject": ["  Am   See ", "Käse", "KA\u{308}SE", "am see", "", " ", 2024, true] });
        assert_eq!(names(&written), ["Am See", "Käse", "2024", "true"]);
        assert_eq!(names(&json!({ "IPTC:Keywords": ["a", "b"] })), ["a", "b"]);
        assert_eq!(names(&json!({ "IPTC:Keywords": ["old"], "XMP-dc:Subject": ["new"] })), ["new"]);
        assert_eq!(names(&json!({ "XMP-pdf:Keywords": "a, b" })), Vec::<String>::new());
    }

    #[test]
    fn a_hierarchy_counts_by_its_last_level_and_only_on_its_own() {
        let lightroom = json!({ "XMP-lr:HierarchicalSubject": ["Reise|Italien", "Reise|Italien|Rom", "Tiere"] });
        assert_eq!(names(&lightroom), ["Italien", "Rom", "Tiere"]);
        assert_eq!(names(&json!({ "XMP-digiKam:TagsList": ["Reise/Italien"] })), ["Italien"]);
        let both = json!({ "XMP-dc:Subject": ["Reise/Italien"], "XMP-lr:HierarchicalSubject": ["Reise|Rom"] });
        assert_eq!(names(&both), ["Reise/Italien"]);
    }

    #[test]
    fn people_in_the_picture_are_no_keywords() {
        let named =
            json!({ "XMP-dc:Subject": ["Oma", "Strand", "anna"], "XMP-iptcExt:PersonInImage": ["Anna", "OMA"] });
        assert_eq!(names(&named), ["Strand"]);
        let faces = json!({
            "XMP-dc:Subject": ["Anna", "Bello", "Strand"],
            "XMP-mwg-rs:RegionName": ["Anna", "Bello"],
            "XMP-mwg-rs:RegionType": ["Face", "Pet"],
        });
        assert_eq!(names(&faces), ["Bello", "Strand"]);
        let unclear = json!({
            "XMP-dc:Subject": ["Anna", "Bello"],
            "XMP-mwg-rs:RegionName": ["Anna", "Bello"],
            "XMP-mwg-rs:RegionType": ["Face"],
        });
        assert_eq!(names(&unclear), Vec::<String>::new());
        assert_eq!(
            names(&json!({ "XMP-dc:Subject": "Anna", "XMP-MP:RegionPersonDisplayName": "Anna" })),
            Vec::<String>::new()
        );
    }

    #[test]
    fn what_no_keyword_can_be_is_left_out() {
        let long = "ä".repeat(MAX_KEYWORD);
        assert_eq!(names(&json!({ "XMP-dc:Subject": [long, long.clone() + "b", "a\u{0}b", {"a": 1}, null] })), [long]);
        let many: Vec<String> = (0..150).map(|number| format!("k{number}")).collect();
        assert_eq!(names(&json!({ "XMP-dc:Subject": many })), many[..MAX_KEYWORDS]);
    }

    #[test]
    fn case_and_the_form_of_unicode_do_not_tell_keywords_apart_but_accents_do() {
        let key = |text: &str| Keyword::new(text).expect("a keyword").key;
        assert_eq!(key("CAFÉ"), key("cafe\u{301}"));
        assert_eq!(key("İ"), key("i\u{307}"));
        assert_ne!(key("Bär"), key("Bar"));
    }
}
