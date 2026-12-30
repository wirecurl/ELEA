//! The JSON files of a Google Takeout. They are told by what is in them, since their names are translated and cut.

use elea_media::is_camera_text;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The largest JSON file that is read; Google's are a few kilobytes.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// How much of a text in it is kept, in characters: more than a caption may have, so that one too long is still noticed.
const MAX_TEXT: usize = 4000;

#[derive(Debug, Clone, PartialEq)]
pub enum Sidecar {
    /// About one photo or video.
    Media(Box<Facts>),
    /// About the album its folder is; the title may be empty.
    Album(String),
}

/// What Google says about a photo or video. People's names in it are left alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a mark of its own in Google Photos")]
pub struct Facts {
    /// The original file name, which the archive cuts when it is long.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// When it was taken, in Unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    pub favourite: bool,
    pub archived: bool,
    pub trashed: bool,
    /// In the locked folder.
    pub locked: bool,
    /// Taken by somebody else: from partner sharing or a shared album.
    pub others: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub latitude: f64,
    pub longitude: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub altitude: Option<f64>,
}

impl Facts {
    /// Joins what two copies of the same file say.
    pub fn join(&mut self, other: &Self) {
        self.title = self.title.take().or_else(|| other.title.clone());
        self.taken_at = self.taken_at.or(other.taken_at);
        self.position = self.position.or(other.position);
        self.caption = self.caption.take().or_else(|| other.caption.clone());
        self.favourite |= other.favourite;
        // A copy that is on view, in the user's own collection, counts more than one that is put away.
        self.archived &= other.archived;
        self.trashed &= other.trashed;
        self.locked &= other.locked;
        self.others &= other.others;
    }
}

/// Whether a file of this name may be one.
pub fn is_description(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".json")
}

/// Reads a JSON file; `None` when it is none of Google Photos.
pub fn parse(bytes: &[u8]) -> Option<Sidecar> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Value::Object(json) = serde_json::from_slice(bytes).ok()? else {
        return None;
    };
    if let Some(taken) = json.get("photoTakenTime") {
        return Some(Sidecar::Media(Box::new(media(&json, taken))));
    }
    // Older exports wrap what describes an album.
    let album = json.get("albumData").and_then(Value::as_object).unwrap_or(&json);
    let describes = ["description", "access", "date", "location", "enrichments", "sharedAlbumComments"];
    let title = album.get("title")?.as_str()?;
    describes.iter().any(|key| album.contains_key(*key)).then(|| Sidecar::Album(kept(title).to_owned()))
}

fn kept(text: &str) -> &str {
    let text = text.trim();
    text.char_indices().nth(MAX_TEXT).map_or(text, |(end, _)| &text[..end])
}

fn media(json: &Map<String, Value>, taken: &Value) -> Facts {
    let flag = |key: &str| json.get(key).and_then(Value::as_bool).unwrap_or(false);
    let text = |key: &str| {
        let text = kept(json.get(key)?.as_str()?);
        (!text.is_empty()).then(|| text.to_owned())
    };
    let origin = json.get("googlePhotosOrigin").and_then(Value::as_object);
    Facts {
        title: text("title"),
        // Google writes 0 for a time it does not know.
        taken_at: taken.get("timestamp").and_then(integer).filter(|&seconds| seconds != 0),
        position: json.get("geoData").and_then(position).or_else(|| json.get("geoDataExif").and_then(position)),
        caption: text("description").filter(|text| !is_camera_text(text)),
        favourite: flag("favorited"),
        archived: flag("archived"),
        trashed: flag("trashed"),
        locked: flag("inLockedFolder"),
        others: origin
            .is_some_and(|origin| origin.contains_key("fromPartnerSharing") || origin.contains_key("fromSharedAlbum")),
    }
}

/// Google writes numbers as strings here and there.
fn integer(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.trim().parse().ok())
}

/// 0,0 stands for no position.
fn position(value: &Value) -> Option<Position> {
    let degrees = |key: &str, most: f64| value.get(key)?.as_f64().filter(|degrees| degrees.abs() <= most);
    let (latitude, longitude) = (degrees("latitude", 90.0)?, degrees("longitude", 180.0)?);
    if latitude == 0.0 && longitude == 0.0 {
        return None;
    }
    let altitude = value.get("altitude").and_then(Value::as_f64).filter(|&altitude| altitude != 0.0);
    Some(Position { latitude, longitude, altitude })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Facts, MAX_TEXT, Position, Sidecar, parse};

    fn media(json: &Value) -> Facts {
        match parse(json.to_string().as_bytes()) {
            Some(Sidecar::Media(facts)) => *facts,
            other => panic!("not about a photo: {other:?}"),
        }
    }

    #[test]
    fn everything_google_says_about_a_photo_is_read() {
        let facts = media(&json!({
            "title": "IMG_1.jpg",
            "description": "  Am Strand\nmit Oma ",
            "imageViews": "3",
            "creationTime": { "timestamp": "1600000000", "formatted": "13.09.2020, 12:26:40 UTC" },
            "photoTakenTime": { "timestamp": "1561939200", "formatted": "01.07.2019, 00:00:00 UTC" },
            "geoData": { "latitude": 54.1, "longitude": 13.4, "altitude": 3.5, "latitudeSpan": 0.0 },
            "geoDataExif": { "latitude": 1.0, "longitude": 1.0, "altitude": 0.0 },
            "people": [{ "name": "Oma" }],
            "favorited": true,
            "archived": true,
            "googlePhotosOrigin": { "mobileUpload": { "deviceType": "ANDROID_PHONE" } },
        }));
        assert_eq!(
            facts,
            Facts {
                title: Some("IMG_1.jpg".to_owned()),
                taken_at: Some(1_561_939_200),
                position: Some(Position { latitude: 54.1, longitude: 13.4, altitude: Some(3.5) }),
                caption: Some("Am Strand\nmit Oma".to_owned()),
                favourite: true,
                archived: true,
                ..Facts::default()
            }
        );
    }

    #[test]
    fn what_a_camera_writes_by_itself_is_no_caption() {
        for (description, caption) in [
            ("OLYMPUS DIGITAL CAMERA         ", None),
            ("DCIM\\100GOPRO", None),
            ("My OLYMPUS DIGITAL CAMERA", Some("My OLYMPUS DIGITAL CAMERA")),
        ] {
            let facts = media(&json!({ "photoTakenTime": {}, "description": description }));
            assert_eq!(facts.caption.as_deref(), caption, "{description}");
        }
    }

    #[test]
    fn no_position_and_no_time_are_none() {
        let nowhere = json!({ "latitude": 0.0, "longitude": 0.0, "altitude": 0.0 });
        let facts = media(&json!({
            "photoTakenTime": { "timestamp": "0" }, "description": "", "geoData": nowhere, "geoDataExif": nowhere,
        }));
        assert_eq!(facts, Facts::default());
        let exif = json!({ "latitude": 47.0, "longitude": 0.0, "altitude": 0.0 });
        let facts = media(&json!({ "photoTakenTime": {}, "geoData": nowhere, "geoDataExif": exif }));
        assert_eq!(facts.position, Some(Position { latitude: 47.0, longitude: 0.0, altitude: None }));
        let absurd = json!({ "latitude": 147.0, "longitude": 1.0 });
        assert_eq!(media(&json!({ "photoTakenTime": {}, "geoData": absurd })).position, None);
    }

    #[test]
    fn times_before_1970_and_the_origin_are_understood() {
        let facts = media(&json!({
            "photoTakenTime": { "timestamp": -86400 }, "trashed": true, "inLockedFolder": true,
            "googlePhotosOrigin": { "fromPartnerSharing": {} },
        }));
        assert_eq!((facts.taken_at, facts.trashed, facts.locked, facts.others), (Some(-86400), true, true, true));
        let shared = json!({ "photoTakenTime": {}, "googlePhotosOrigin": { "fromSharedAlbum": {} } });
        assert!(media(&shared).others);
    }

    #[test]
    fn albums_are_told_in_both_forms_and_other_json_is_not() {
        let album = |json: Value| parse(json.to_string().as_bytes());
        let title = |title: &str| Some(Sidecar::Album(title.to_owned()));
        assert_eq!(
            album(json!({ "title": "Urlaub 2019", "description": "", "access": "protected" })),
            title("Urlaub 2019")
        );
        assert_eq!(album(json!({ "albumData": { "title": "Alt", "date": {} } })), title("Alt"));
        assert_eq!(album(json!({ "title": "", "description": "" })), title(""));
        for other in [json!({ "title": "A document" }), json!([1]), json!("x"), json!({ "print-subscriptions": [] })] {
            assert_eq!(album(other.clone()), None, "{other}");
        }
        assert_eq!(parse(b"{\"title\": "), None);
        assert_eq!(parse("\u{feff}{\"title\":\"x\",\"date\":{}}".as_bytes()), title("x"));
    }

    #[test]
    fn texts_without_end_are_cut() {
        let endless = "ä".repeat(100_000);
        let facts = media(&json!({ "photoTakenTime": {}, "title": endless, "description": endless }));
        let length = |text: Option<String>| text.map(|text| text.chars().count());
        assert_eq!((length(facts.title), length(facts.caption)), (Some(MAX_TEXT), Some(MAX_TEXT)));
        let album = parse(json!({ "title": endless, "date": {} }).to_string().as_bytes());
        assert_eq!(album, Some(Sidecar::Album("ä".repeat(MAX_TEXT))));
    }

    #[test]
    fn json_nested_without_end_is_none_of_google() {
        let depth = 400_000;
        assert_eq!(parse(format!("{}{}", "[".repeat(depth), "]".repeat(depth)).as_bytes()), None);
        assert_eq!(parse("{\"photoTakenTime\":".repeat(depth / 10).as_bytes()), None);
    }

    #[test]
    fn copies_of_a_file_join_what_is_said_about_them() {
        let mut facts = Facts { archived: true, trashed: true, caption: Some("a".to_owned()), ..Facts::default() };
        facts.join(&Facts {
            caption: Some("b".to_owned()),
            taken_at: Some(1),
            favourite: true,
            archived: true,
            ..Facts::default()
        });
        assert_eq!((facts.caption.as_deref(), facts.taken_at), (Some("a"), Some(1)));
        assert_eq!((facts.favourite, facts.archived, facts.trashed), (true, true, false));
    }
}
