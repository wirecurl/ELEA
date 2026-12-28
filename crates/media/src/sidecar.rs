//! What a program for sorting or developing photos writes about one into the `.xmp` file beside it.

use elea_protocol::Keyword;
use serde_json::{Map, Value};

use crate::camera_text::is_camera_text;
use crate::capture_time::moment;
use crate::labels::{Labels, stars};
use crate::metadata::Tags;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sidecar {
    /// 1 to 5 stars, 0 when it says that there are none, and empty when it does not speak of them.
    pub rating: Option<u8>,
    pub keywords: Vec<Keyword>,
    /// Its description, else its title, passing over what a camera writes by itself.
    pub caption: Option<String>,
    /// When it was written, in seconds since 1970.
    pub written_at: Option<i64>,
}

impl Sidecar {
    /// From exiftool's JSON object for the file; `None` when that is no XMP.
    pub(crate) fn of(raw: &Map<String, Value>) -> Option<Self> {
        if raw.get("File:FileType").and_then(Value::as_str) != Some("XMP") {
            return None;
        }
        let tags = Tags::new(raw);
        Some(Self {
            rating: stars(&tags),
            keywords: Labels::of(raw).keywords,
            caption: ["XMP-dc:Description", "XMP-dc:Title"]
                .iter()
                .find_map(|key| text(raw, &tags, key).filter(|text| !is_camera_text(text))),
            written_at: tags.string(&["XMP-xmp:MetadataDate"]).as_deref().and_then(moment),
        })
    }
}

/// The text under `key` in the default language, else in the first one it is written in.
fn text(raw: &Map<String, Value>, tags: &Tags, key: &str) -> Option<String> {
    tags.string(&[key]).or_else(|| {
        let translated = |name: &&String| name.strip_prefix(key).is_some_and(|rest| rest.starts_with('-'));
        raw.keys().filter(translated).find_map(|name| tags.string(&[name]))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(mut tags: Value) -> Sidecar {
        tags["File:FileType"] = json!("XMP");
        Sidecar::of(tags.as_object().expect("an object")).expect("a sidecar")
    }

    #[test]
    fn only_xmp_is_a_sidecar() {
        for tags in
            [json!({}), json!({ "File:FileType": "TXT" }), json!({ "File:FileType": "JPEG", "XMP-xmp:Rating": 3 })]
        {
            assert_eq!(Sidecar::of(tags.as_object().expect("an object")), None, "{tags}");
        }
        assert_eq!(read(json!({})), Sidecar::default());
    }

    #[test]
    fn no_stars_are_told_apart_from_nothing_said_of_them() {
        for (rating, expected) in [
            (json!(4), Some(4)),
            (json!("5"), Some(5)),
            (json!(0), Some(0)),
            (json!(-1), Some(0)),
            (json!(99), None),
            (json!("good"), None),
        ] {
            assert_eq!(read(json!({ "XMP-xmp:Rating": rating })).rating, expected, "{rating}");
        }
    }

    #[test]
    fn the_caption_is_the_description_else_the_title() {
        for (tags, expected) in [
            (json!({ "XMP-dc:Title": "Am See", "XMP-dc:Description": "Ein Tag\nam See" }), Some("Ein Tag\nam See")),
            (json!({ "XMP-dc:Title": "Am See", "XMP-dc:Description": "  " }), Some("Am See")),
            (json!({ "XMP-dc:Title": 2024 }), Some("2024")),
            (json!({ "XMP-dc:Description-de": "Am See", "XMP-dc:Title": "Lake" }), Some("Am See")),
            (
                json!({ "XMP-dc:Title": "Am See", "XMP-dc:Description": "OLYMPUS DIGITAL CAMERA         " }),
                Some("Am See"),
            ),
            (json!({ "XMP-dc:Title": "SONY DSC", "XMP-dc:Description": "SONY DSC" }), None),
            (json!({ "XMP-dc:Title": "See", "XMP-dc:Description": "Oma mit SONY DSC" }), Some("Oma mit SONY DSC")),
            (json!({ "XMP-dc:DescriptionWriter": "Anna", "XMP-photoshop:Headline": "See" }), None),
        ] {
            assert_eq!(read(tags.clone()).caption.as_deref(), expected, "{tags}");
        }
    }

    #[test]
    fn when_it_was_written_counts_in_any_time_zone() {
        for (written, expected) in [
            ("2026:12:20 10:00:00+01:00", Some(1_797_757_200)),
            ("2026:12:20 09:00:00Z", Some(1_797_757_200)),
            ("2026:12:20 09:00:00.899614", Some(1_797_757_200)),
            ("2026:12:20", None),
            ("soon", None),
        ] {
            assert_eq!(read(json!({ "XMP-xmp:MetadataDate": written })).written_at, expected, "{written}");
        }
    }
}
