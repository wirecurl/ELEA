//! Straightening what a tilted camera made lean, and the projective maps that takes.

use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

/// The furthest either number of a [`Perspective`] goes.
pub const MAX_TILT: f64 = 100.0;
/// The tilt of the camera that stands for, as its tangent: 30 degrees.
const STEEPEST: f64 = 0.577_350_269_189_625_8;
/// How far the camera is taken to be from the picture, in halves of its diagonal: the main lens of a phone, about 26 mm.
/// The files of many photos do not say it, and leaning lines get straight with any.
const DISTANCE: f64 = 1.2;
/// The least a coordinate is divided by. What is that far outside the photo was beside the camera or behind it.
const HORIZON: f64 = 1e-3;

/// By how much a photo is shown as if the camera had not been tilted, which straightens lines that lean.
///
/// 100 stands for 30 degrees. With `R` half the diagonal of the photo as displayed, `X` and `Y` counted from its centre
/// in halves of the diagonal, `X` to the right and `Y` down, `h` and `v` a hundredth of `horizontal` and `vertical`
/// times `tan 30°`, `s = sqrt(1 + h² + v²)` and `d = h X + v Y`, the point `(X, Y)` of the photo goes to
///
/// `((X + h d / (1 + s)) / (1 + d / 1.2), (Y + v d / (1 + s)) / (1 + d / 1.2))`.
///
/// That is the picture of a camera turned back, for a lens of about 26 mm: the centre stays where it is, and buildings
/// keep their proportions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Perspective {
    /// Above 0 the lower part gets smaller and the upper one larger: for a camera that looked up. -100 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub vertical: f64,
    /// Above 0 the right part gets smaller and the left one larger. -100 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub horizontal: f64,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_zero(number: &f64) -> bool {
    *number == 0.0
}

impl Perspective {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_neutral(self) -> bool {
        self == Self::default()
    }

    /// Whether both numbers are in their range.
    #[must_use]
    pub fn is_valid(self) -> bool {
        [self.vertical, self.horizontal].iter().all(|number| (-MAX_TILT..=MAX_TILT).contains(number))
    }

    /// From the pixels of a photo of `width` x `height` to where they show, in pixels of a frame as large.
    #[must_use]
    pub fn projection(self, width: f64, height: f64) -> Projection {
        self.along(width, height, 1.0)
    }

    /// The way back from [`Self::projection`].
    #[must_use]
    pub fn way_back(self, width: f64, height: f64) -> Projection {
        self.along(width, height, -1.0)
    }

    /// A turn of the camera and the one the other way round are the inverse of each other, but for the scale.
    fn along(self, width: f64, height: f64, direction: f64) -> Projection {
        let [h, v] = [self.horizontal, self.vertical].map(|number| number / MAX_TILT * STEEPEST);
        let slope = (1.0 + h * h + v * v).sqrt();
        let fade = direction * 2.0 / (DISTANCE * width.hypot(height));
        let part = direction / (1.0 + slope);
        let diagonal = if direction < 0.0 { slope } else { 1.0 };
        Projection::shift(-width / 2.0, -height / 2.0)
            .then(&Projection([
                [diagonal + h * h * part, h * v * part, 0.0],
                [h * v * part, diagonal + v * v * part, 0.0],
                [h * fade, v * fade, diagonal],
            ]))
            .then(&Projection::shift(width / 2.0, height / 2.0))
    }
}

/// A map of a plane that keeps straight lines straight, as the matrix that `(x, y, 1)` is multiplied by; the result is
/// divided by its last number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection([[f64; 3]; 3]);

impl Projection {
    /// The affine map that takes `(x, y)` to `(a x + b y + left, c x + d y + top)`.
    #[must_use]
    pub fn affine([a, b, left]: [f64; 3], [c, d, top]: [f64; 3]) -> Self {
        Self([[a, b, left], [c, d, top], [0.0, 0.0, 1.0]])
    }

    #[must_use]
    pub fn shift(x: f64, y: f64) -> Self {
        Self::affine([1.0, 0.0, x], [0.0, 1.0, y])
    }

    /// The matrix, row by row.
    #[must_use]
    pub fn rows(&self) -> [[f64; 3]; 3] {
        self.0
    }

    /// First this, then `next`.
    #[must_use]
    pub fn then(&self, next: &Self) -> Self {
        Self(next.0.map(|row| {
            std::array::from_fn(|column| row.iter().zip(&self.0).map(|(by, before)| by * before[column]).sum())
        }))
    }

    /// Where the point `x`, `y` goes.
    #[must_use]
    #[inline]
    pub fn point(&self, x: f64, y: f64) -> (f64, f64) {
        let [across, down, depth] = self.0.map(|[a, b, c]| a * x + b * y + c);
        let depth = depth.max(HORIZON);
        (across / depth, down / depth)
    }

    /// How fast the result moves at the point `x`, `y`: its `x` with each of the two, then its `y`.
    #[must_use]
    #[inline]
    pub fn slopes(&self, x: f64, y: f64) -> [[f64; 2]; 2] {
        let (across, down) = self.point(x, y);
        let [first, second, fading] = self.0;
        let depth = (fading[0] * x + fading[1] * y + fading[2]).max(HORIZON);
        [(first, across), (second, down)]
            .map(|(row, at)| [(row[0] - at * fading[0]) / depth, (row[1] - at * fading[1]) / depth])
    }
}

/// One of a request, which must not hold what this version does not know.
pub(crate) fn strict<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Perspective>, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Strict {
        #[serde(default)]
        vertical: f64,
        #[serde(default)]
        horizontal: f64,
    }
    let perspective = Option::<Strict>::deserialize(deserializer)?;
    Ok(perspective.map(|Strict { vertical, horizontal }| Perspective { vertical, horizontal }))
}
