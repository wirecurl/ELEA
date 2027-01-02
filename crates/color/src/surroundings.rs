//! How somebody or something in a photo differs from what is around it, for choosing what may be done with it.

use crate::sky::colours;
use crate::subject::Subject;

/// From how much of a pixel on it counts as the subject, and below how much as what is around it. What lies between is
/// its edge.
const SUBJECT: f32 = 0.6;
const AROUND: f32 = 0.4;
/// Which share of the photo has to be around the subject to count.
const LEAST: f64 = 0.02;

/// The subject of a photo in numbers of Oklab. They only serve to compare it with its surroundings: how light somebody
/// should be is nothing a photo can tell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubjectTones {
    /// Half of it is darker.
    pub lightness: f64,
    /// What is around it, unless it fills the photo.
    pub around: Option<Surroundings>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surroundings {
    /// Half of them is darker.
    pub lightness: f64,
    /// How colourful they are on average.
    pub chroma: f64,
}

impl SubjectTones {
    /// Reads pixels of sRGB with 8 bits per channel, red, green and blue in turn, of the whole photo without its edit, in
    /// which the subject is at `subject`. A few ten thousand are plenty. `None` when nothing is clearly of it.
    #[must_use]
    pub fn new(pixels: &[u8], size: (u32, u32), subject: &Subject) -> Option<Self> {
        let colours = colours(pixels, size);
        if colours.is_empty() {
            return None;
        }
        let parts = subject.in_cells(crate::grid::sides(size));
        let of = |is_wanted: fn(f32) -> bool| -> Vec<[f64; 3]> {
            colours.iter().zip(&parts).filter(|(_, part)| is_wanted(**part)).map(|(colour, _)| *colour).collect()
        };
        let around = of(|part| part < AROUND);
        #[expect(clippy::cast_precision_loss, reason = "a photo has fewer pixels than f64 can count")]
        let [found, all] = [around.len() as f64, colours.len() as f64];
        let surroundings = || {
            let chroma = around.iter().map(|[_, red, yellow]| red.hypot(*yellow)).sum::<f64>() / found;
            Some(Surroundings { lightness: middle(&around)?, chroma })
        };
        Some(Self {
            lightness: middle(&of(|part| part > SUBJECT))?,
            around: if found < LEAST * all { None } else { surroundings() },
        })
    }
}

fn middle(colours: &[[f64; 3]]) -> Option<f64> {
    let mut lightness: Vec<f64> = colours.iter().map(|[lightness, ..]| *lightness).collect();
    lightness.sort_by(f64::total_cmp);
    lightness.get(lightness.len() / 2).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (20, 10);

    /// Somebody of this colour on the left up to a column, before surroundings of the other one.
    fn tones(until: u32, somebody: [u8; 3], around: [u8; 3]) -> Option<SubjectTones> {
        let columns = || (0..SIZE.0 * SIZE.1).map(|at| at % SIZE.0);
        let pixels: Vec<u8> = columns().flat_map(|x| if x < until { somebody } else { around }).collect();
        let map = columns().map(|x| if x < until { 255 } else { 0 }).collect();
        SubjectTones::new(&pixels, SIZE, &Subject::new(SIZE, map).expect("a map"))
    }

    #[test]
    fn somebody_is_told_from_what_is_around_them() {
        let found = tones(8, [90, 60, 40], [200, 220, 240]).expect("somebody");
        let around = found.around.expect("surroundings");
        assert!(found.lightness < 0.5 && around.lightness > 0.85 && around.chroma > 0.02, "{found:?}");
        let grey = tones(8, [200, 30, 30], [128; 3]).expect("somebody").around.expect("surroundings");
        assert!(grey.chroma < 1e-6, "{grey:?}");
    }

    #[test]
    fn an_edge_is_nothing_around_them_and_there_has_to_be_somebody() {
        assert_eq!(tones(20, [90; 3], [0; 3]).expect("somebody").around, None);
        assert!(tones(19, [90; 3], [0; 3]).expect("somebody").around.is_some());
        assert_eq!(tones(0, [90; 3], [90; 3]), None);
        let all = Subject::new((2, 2), vec![255; 4]).expect("a map");
        for (pixels, size) in [(&[200; 12][..], (3, 2)), (&[][..], (0, 0))] {
            assert_eq!(SubjectTones::new(pixels, size, &all), None);
        }
    }
}
