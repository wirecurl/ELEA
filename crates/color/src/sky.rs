//! What the sky of a photo looks like, for choosing what may be done with it.

use crate::color::oklab;
use crate::grid::sides;
use crate::space::{Space, apply, decode};
use crate::subject::Subject;

/// How much of a pixel has to be sky to count: less may be a twig or the edge of a roof.
const SKY: f32 = 0.6;
/// From which level of all channels on light counts as lost.
const LOST: u8 = 245;
/// Between which hues, in degrees, and from which chroma on a colour counts as blue and as warm.
const BLUE: ([f64; 2], f64) = ([200.0, 290.0], 0.03);
const WARM: ([f64; 2], f64) = ([15.0, 105.0], 0.05);
/// Keeps a sky of a single row or column from having any slope across it.
const LEVEL: f64 = 1e-9;

/// The sky of a photo in numbers, its colours those of Oklab. Shares go from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyTones {
    /// Half of it is darker.
    pub lightness: f64,
    /// How far its lightness is from one that changes evenly across the photo, as that of a clear sky does.
    pub clouds: f64,
    /// How colourful, how red and how yellow it is on average.
    pub chroma: f64,
    pub red: f64,
    pub yellow: f64,
    /// Which share of it is blue, is warm and is lost in white.
    pub blue: f64,
    pub warm: f64,
    pub lost: f64,
}

/// A pixel of the sky: its colour, and where it is in parts of the longer side.
struct Spot {
    lab: [f64; 3],
    place: [f64; 2],
    is_lost: bool,
}

impl SkyTones {
    /// Reads pixels of sRGB with 8 bits per channel, red, green and blue in turn, of the whole photo without its edit, in
    /// which the sky is at `sky`. A few ten thousand are plenty. `None` when nothing of it is clearly sky.
    #[must_use]
    pub fn new(pixels: &[u8], size: (u32, u32), sky: &Subject) -> Option<Self> {
        let spots = spots_of(pixels, size, sky);
        let mut lightness: Vec<f64> = spots.iter().map(|spot| spot.lab[0]).collect();
        lightness.sort_by(f64::total_cmp);
        let share = |(hues, least): ([f64; 2], f64)| {
            mean(&spots, |Spot { lab: [_, red, yellow], .. }| {
                let hue = yellow.atan2(*red).to_degrees().rem_euclid(360.0);
                f64::from(red.hypot(*yellow) > least && hues[0] < hue && hue < hues[1])
            })
        };
        Some(Self {
            lightness: *lightness.get(lightness.len() / 2)?,
            clouds: unevenness(&spots),
            chroma: mean(&spots, |spot| spot.lab[1].hypot(spot.lab[2])),
            red: mean(&spots, |spot| spot.lab[1]),
            yellow: mean(&spots, |spot| spot.lab[2]),
            blue: share(BLUE),
            warm: share(WARM),
            lost: mean(&spots, |spot| f64::from(spot.is_lost)),
        })
    }
}

/// The colours of pixels of sRGB in Oklab. There are none when there are not as many as the size says.
pub(crate) fn colours(pixels: &[u8], size: (u32, u32)) -> Vec<[f64; 3]> {
    let (pixels, (width, height)) = (pixels.as_chunks::<3>().0, sides(size));
    if pixels.len() != width * height {
        return Vec::new();
    }
    let light: Vec<f64> = (0..=u8::MAX).map(|level| decode(f64::from(level) / 255.0)).collect();
    let to_working = Space::Srgb.to_working();
    let colour = |pixel: &[u8; 3]| oklab(apply(&to_working, pixel.map(|channel| light[usize::from(channel)])));
    pixels.iter().map(colour).collect()
}

fn spots_of(pixels: &[u8], size: (u32, u32), sky: &Subject) -> Vec<Spot> {
    let (colours, size) = (colours(pixels, size), sides(size));
    if colours.is_empty() {
        return Vec::new();
    }
    let (parts, long) = (sky.in_cells(size), size.0.max(size.1));
    let sky = colours.into_iter().zip(pixels.as_chunks::<3>().0).zip(parts).enumerate();
    sky.filter(|(_, (_, part))| *part > SKY)
        .map(|(index, ((lab, pixel), _))| Spot {
            lab,
            place: [index % size.0, index / size.0].map(|at| part_of(at, long)),
            is_lost: pixel.iter().all(|channel| *channel >= LOST),
        })
        .collect()
}

/// The deviation of the lightness from the plane that fits it best.
fn unevenness(spots: &[Spot]) -> f64 {
    let lightness = mean(spots, |spot| spot.lab[0]);
    let middle = [0, 1].map(|axis| mean(spots, |spot| spot.place[axis]));
    let off = |spot: &Spot| [spot.place[0] - middle[0], spot.place[1] - middle[1], spot.lab[0] - lightness];
    let both = |one: usize, other: usize| mean(spots, |spot| off(spot)[one] * off(spot)[other]);
    let (across, down, skew) = (both(0, 0) + LEVEL, both(1, 1) + LEVEL, both(0, 1));
    let (to_right, to_bottom) = (both(0, 2), both(1, 2));
    let whole = across * down - skew * skew;
    let slopes = [(down * to_right - skew * to_bottom) / whole, (across * to_bottom - skew * to_right) / whole];
    mean(spots, |spot| {
        let [x, y, lightness] = off(spot);
        (lightness - slopes[0] * x - slopes[1] * y).powi(2)
    })
    .sqrt()
}

#[expect(clippy::cast_precision_loss, reason = "a photo has fewer pixels than f64 can count")]
fn mean(spots: &[Spot], value: impl Fn(&Spot) -> f64) -> f64 {
    spots.iter().map(value).sum::<f64>() / spots.len() as f64
}

#[expect(clippy::cast_precision_loss, reason = "a photo has fewer pixels along a side than f64 can count")]
fn part_of(at: usize, long: usize) -> f64 {
    (at as f64 + 0.5) / long as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (40, 30);

    fn tones(sky: impl Fn(u32, u32) -> [u8; 3]) -> SkyTones {
        // The lower third is a black ground, which the map leaves out.
        let places = (0..SIZE.0 * SIZE.1).map(|at| (at % SIZE.0, at / SIZE.0));
        let pixels: Vec<u8> = places.clone().flat_map(|(x, y)| if y < 20 { sky(x, y) } else { [0; 3] }).collect();
        let map = places.map(|(_, y)| if y < 20 { 255 } else { 0 }).collect();
        SkyTones::new(&pixels, SIZE, &Subject::new(SIZE, map).expect("a map")).expect("a sky")
    }

    fn level(value: u32) -> u8 {
        u8::try_from(value).expect("a level")
    }

    #[test]
    fn a_clear_sky_has_no_clouds_however_it_fades() {
        let clear = tones(|x, y| [level(60 + 4 * y), level(110 + 3 * y + x / 2), level(190 + y)]);
        assert!(clear.clouds < 0.02, "{clear:?}");
        assert!(clear.blue > 0.9 && clear.warm < 0.01 && clear.lost < 0.01 && clear.yellow < 0.0, "{clear:?}");
        let cloudy = tones(|x, y| if (x / 8 + y / 5) % 2 == 0 { [235; 3] } else { [90, 140, 210] });
        assert!(cloudy.clouds > 0.1 && (0.4..0.6).contains(&cloudy.blue), "{cloudy:?}");
    }

    #[test]
    fn the_ground_does_not_count() {
        let white = tones(|_, _| [250; 3]);
        assert!(white.lightness > 0.95 && white.lost > 0.99 && white.chroma < 1e-6 && white.clouds < 1e-9, "{white:?}");
        let glowing = tones(|_, _| [250, 160, 60]);
        assert!(
            glowing.warm > 0.99 && glowing.chroma > 0.12 && glowing.red > 0.0 && glowing.yellow > 0.0,
            "{glowing:?}"
        );
    }

    #[test]
    fn there_has_to_be_a_sky() {
        let none = Subject::new((2, 2), vec![100; 4]).expect("a map");
        assert_eq!(SkyTones::new(&[200; 12], (2, 2), &none), None);
        let all = Subject::new((2, 2), vec![255; 4]).expect("a map");
        for (pixels, size) in [(&[200; 12][..], (3, 2)), (&[][..], (0, 0))] {
            assert_eq!(SkyTones::new(pixels, size, &all), None);
        }
        let row = SkyTones::new(&[200; 12], (4, 1), &all).expect("a sky");
        assert!(row.clouds < 1e-9 && row.lightness > 0.5, "{row:?}");
    }
}
