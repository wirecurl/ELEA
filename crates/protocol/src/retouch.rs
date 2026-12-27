//! Retouching: spots of a photo that show another part of it instead.

use elea_retouch::{Piece, Spot};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

/// A stroke over something that is to go, which shows other parts of the photo instead: dust, a pimple, a cable.
///
/// It lies in the photo as its file is displayed, before everything else the edit does, so it stays on what it was made
/// for. All lengths are parts of the longer side of that picture, and points are `[x, y]` from its upper left corner,
/// `x` to the right and `y` down.
///
/// Its patches are fitted to what is around it and show the file, never what another spot made of it; the crate
/// `elea-retouch` defines that and `cases.json` beside its manifest holds examples. Of two spots on the same place the
/// later one shows. All strokes of a photo together are at most 20 longer sides long.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetouchSpot {
    /// 0.002 to 0.05.
    #[schema(minimum = 0.002, maximum = 0.05)]
    pub radius: f64,
    /// Whether it shows its patches as they are, not fitted to what is around it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schema(required = false)]
    pub copies: bool,
    /// The parts of the stroke from its start to its end, of which each has a patch of its own and begins at exactly
    /// the point where the one before ends. At most 200 in all spots of a photo.
    #[schema(min_items = 1, max_items = 12)]
    pub pieces: Vec<RetouchPiece>,
}

/// A part of the stroke of a spot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetouchPiece {
    /// Within the photo, and at most 3000 in all spots of it.
    #[schema(min_items = 1)]
    pub points: Vec<[f64; 2]>,
    /// The way from here to its patch, at least two radii. All that the piece covers of the photo, as a rectangle, lies
    /// within the photo there, too.
    pub from: [f64; 2],
}

impl RetouchSpot {
    /// Those of an edit if this version knows all there is about them, whatever photo they are in.
    pub fn all_known<'de, D: Deserializer<'de>>(spots: D) -> Option<Vec<Self>> {
        strict(spots).ok().flatten().filter(|spots| Self::are_valid(spots, 1, 1))
    }

    /// Whether these may be the spots of a photo of `width` x `height` pixels as displayed.
    #[must_use]
    pub fn are_valid(spots: &[Self], width: u32, height: u32) -> bool {
        elea_retouch::are_valid(&spots.iter().map(Spot::from).collect::<Vec<_>>(), (width, height))
    }
}

impl From<&RetouchSpot> for Spot {
    fn from(RetouchSpot { radius, copies, pieces }: &RetouchSpot) -> Self {
        let piece = |RetouchPiece { points, from }: &RetouchPiece| Piece { points: points.clone(), from: *from };
        Self { radius: *radius, copies: *copies, pieces: pieces.iter().map(piece).collect() }
    }
}

/// Spots that refuse fields they do not know, which responses may have.
pub(crate) fn strict<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<RetouchSpot>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct StrictSpot {
        radius: f64,
        #[serde(default)]
        copies: bool,
        pieces: Vec<StrictPiece>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct StrictPiece {
        points: Vec<[f64; 2]>,
        from: [f64; 2],
    }
    let piece = |StrictPiece { points, from }| RetouchPiece { points, from };
    let spots =
        Vec::<StrictSpot>::deserialize(deserializer)?.into_iter().map(|StrictSpot { radius, copies, pieces }| {
            RetouchSpot { radius, copies, pieces: pieces.into_iter().map(piece).collect() }
        });
    Ok(Some(spots.collect()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[derive(Debug, Deserialize)]
    struct Request {
        #[serde(default, deserialize_with = "strict")]
        retouch: Option<Vec<RetouchSpot>>,
    }

    fn read(retouch: &Value) -> Result<Option<Vec<RetouchSpot>>, serde_json::Error> {
        serde_json::from_value::<Request>(json!({ "retouch": retouch })).map(|request| request.retouch)
    }

    fn spots() -> Value {
        json!([
            { "radius": 0.01, "pieces": [{ "points": [[0.4, 0.3]], "from": [0.05, 0.0] }] },
            { "radius": 0.004, "copies": true, "pieces": [
                { "points": [[0.1, 0.1], [0.2, 0.12]], "from": [0.0, 0.03] },
                { "points": [[0.2, 0.12], [0.3, 0.1]], "from": [0.02, -0.03] },
            ] },
        ])
    }

    #[test]
    fn spots_are_written_as_they_were_read() {
        let known = read(&spots()).expect("known fields only").expect("spots");
        assert!(RetouchSpot::are_valid(&known, 6000, 4000));
        assert_eq!(serde_json::to_value(&known).expect("JSON"), spots());
        assert_eq!(serde_json::from_value::<Vec<RetouchSpot>>(spots()).expect("spots"), known);
        assert_eq!(serde_json::from_value::<Request>(json!({})).expect("no spots").retouch, None);
        assert_eq!(read(&json!([])).expect("an empty list"), Some(Vec::new()));
    }

    #[test]
    fn fields_of_a_later_version_are_refused_only_in_requests() {
        for path in ["/0", "/1/pieces/0"] {
            let mut later = spots();
            later.pointer_mut(path).expect("a place")["later"] = json!(1);
            assert!(serde_json::from_value::<Vec<RetouchSpot>>(later.clone()).is_ok(), "{path}");
            assert!(read(&later).is_err(), "{path}");
        }
    }

    #[test]
    fn spots_of_a_later_version_are_not_known() {
        let known = RetouchSpot::all_known(spots()).expect("known");
        assert_eq!(json!(known), spots());
        let mut later = spots();
        later[1]["pieces"][0]["later"] = json!(1);
        let many = json!(vec![spots()[0].clone(); 101]);
        for unknown in [later, many, json!({ "all": true })] {
            assert_eq!(RetouchSpot::all_known(&unknown), None);
        }
    }

    #[test]
    fn what_is_no_spot_is_refused() {
        assert!(read(&Value::Null).is_err());
        for path in
            ["/0", "/0/radius", "/0/pieces", "/0/pieces/0", "/0/pieces/0/points", "/0/pieces/0/from", "/1/copies"]
        {
            let mut broken = spots();
            *broken.pointer_mut(path).expect("a place") = Value::Null;
            assert!(read(&broken).is_err(), "{path}");
        }
        let mut deep = spots();
        deep[0]["pieces"][0]["from"] = json!([0.1, 0.1, 0.1]);
        assert!(read(&deep).is_err());
    }

    #[test]
    fn whether_spots_are_valid_depends_on_the_photo() {
        let known = read(&spots()).expect("known fields only").expect("spots");
        assert!(!RetouchSpot::are_valid(&known, 6000, 1500), "the first is outside");
        assert!(!RetouchSpot::are_valid(&known, 1500, 6000), "so it is here");
    }
}
