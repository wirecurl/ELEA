//! Eyes that a flash made red.

use elea_retouch::Eye;
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

/// A red pupil that is darkened. Where it is was found once, near where somebody pointed at, and is kept, so that it
/// looks the same everywhere and for good; the crate `elea-retouch` defines both, and `cases.json` beside its manifest
/// holds examples.
///
/// It lies in the photo as its file is displayed, like a spot of retouching, in parts of the longer side of that picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RedEye {
    /// Its middle, `[x, y]` from the upper left corner, within the photo.
    pub at: [f64; 2],
    /// 0.0002 to 0.05. Nothing changes further away.
    #[schema(minimum = 0.0002, maximum = 0.05)]
    pub radius: f64,
    /// How red a pixel is at least that changes, 0.1 to 20: `(r + 0.02) / (max(g, b) + 0.02)`, with the channels as the
    /// file has them, from 0 to 1.
    #[schema(minimum = 0.1, maximum = 20.0)]
    pub least: f64,
}

impl RedEye {
    /// Those of an edit if this version knows all there is about them, whatever photo they are in.
    pub fn all_known<'de, D: Deserializer<'de>>(eyes: D) -> Option<Vec<Self>> {
        strict(eyes).ok().flatten().filter(|eyes| Self::are_valid(eyes, 1, 1))
    }

    /// Whether these may be the eyes of a photo of `width` x `height` pixels as displayed.
    #[must_use]
    pub fn are_valid(eyes: &[Self], width: u32, height: u32) -> bool {
        elea_retouch::are_valid_eyes(&eyes.iter().map(Eye::from).collect::<Vec<_>>(), (width, height))
    }
}

impl From<&RedEye> for Eye {
    fn from(RedEye { at, radius, least }: &RedEye) -> Self {
        Self { at: *at, radius: *radius, least: *least }
    }
}

/// Eyes that refuse fields they do not know, which responses may have.
pub(crate) fn strict<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<RedEye>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct StrictEye {
        at: [f64; 2],
        radius: f64,
        least: f64,
    }
    let eyes = Vec::<StrictEye>::deserialize(deserializer)?.into_iter();
    Ok(Some(eyes.map(|StrictEye { at, radius, least }| RedEye { at, radius, least }).collect()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[derive(Debug, Deserialize)]
    struct Request {
        #[serde(default, deserialize_with = "strict")]
        eyes: Option<Vec<RedEye>>,
    }

    fn read(eyes: &Value) -> Result<Option<Vec<RedEye>>, serde_json::Error> {
        serde_json::from_value::<Request>(json!({ "eyes": eyes })).map(|request| request.eyes)
    }

    fn eyes() -> Value {
        json!([{ "at": [0.4, 0.3], "radius": 0.01, "least": 1.9 }, { "at": [0.5, 0.31], "radius": 0.011, "least": 2.4 }])
    }

    #[test]
    fn eyes_are_written_as_they_were_read() {
        let known = read(&eyes()).expect("known fields only").expect("eyes");
        assert!(RedEye::are_valid(&known, 6000, 4000));
        assert!(!RedEye::are_valid(&known, 6000, 1500), "outside of this photo");
        assert_eq!(serde_json::to_value(&known).expect("JSON"), eyes());
        assert_eq!(serde_json::from_value::<Request>(json!({})).expect("no eyes").eyes, None);
        assert_eq!(read(&json!([])).expect("an empty list"), Some(Vec::new()));
    }

    #[test]
    fn fields_of_a_later_version_are_refused_only_in_requests() {
        let mut later = eyes();
        later[1]["later"] = json!(1);
        assert!(serde_json::from_value::<Vec<RedEye>>(later.clone()).is_ok());
        assert!(read(&later).is_err());
    }

    #[test]
    fn eyes_of_a_later_version_are_not_known() {
        assert_eq!(RedEye::all_known(eyes()).map(|known| json!(known)), Some(eyes()));
        let mut later = eyes();
        later[1]["later"] = json!(1);
        let many = json!(vec![eyes()[0].clone(); 101]);
        for unknown in [later, many, json!({ "all": true })] {
            assert_eq!(RedEye::all_known(&unknown), None);
        }
    }

    #[test]
    fn what_is_no_eye_is_refused() {
        assert!(read(&Value::Null).is_err());
        for path in ["/0", "/0/at", "/0/at/1", "/0/radius", "/1/least"] {
            let mut broken = eyes();
            *broken.pointer_mut(path).expect("a place") = Value::Null;
            assert!(read(&broken).is_err(), "{path}");
        }
        let mut deep = eyes();
        deep[0]["at"] = json!([0.1, 0.1, 0.1]);
        assert!(read(&deep).is_err());
    }
}
