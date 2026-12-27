//! What most of the places around a spot say. A few that say something else are of another thing that begins there,
//! an eye or the edge of a roof, and must not run into the spot.

/// What counts fully is at least this far from the usual, of 1.
const LEAST: f32 = 0.04;

/// How much here differs from the patch at most places.
#[derive(Debug, Clone, Copy)]
pub struct Usual {
    middle: [f32; 3],
    /// How far from it a place counts half.
    wide: f32,
}

impl Usual {
    /// Of differences between colours with a white of `white`; none of nothing.
    pub fn of(differences: &[[f32; 3]], white: f32) -> Option<Self> {
        if differences.is_empty() {
            return None;
        }
        let middle = std::array::from_fn(|channel| median(differences.iter().map(|difference| difference[channel])));
        let far = median(differences.iter().map(|difference| distance(*difference, middle)));
        Some(Self { middle, wide: (3.0 * far).max(LEAST * white) })
    }

    /// How much a place counts that differs by this, up to 1.
    pub fn trust(&self, difference: [f32; 3]) -> f32 {
        let far = distance(difference, self.middle) / self.wide;
        (1.0 + far * far).recip()
    }
}

pub fn distance(tone: [f32; 3], other: [f32; 3]) -> f32 {
    ((tone[0] - other[0]).powi(2) + (tone[1] - other[1]).powi(2) + (tone[2] - other[2]).powi(2)).sqrt()
}

pub fn median(numbers: impl Iterator<Item = f32>) -> f32 {
    let mut numbers: Vec<_> = numbers.collect();
    let half = numbers.len() / 2;
    if numbers.is_empty() { 0.0 } else { *numbers.select_nth_unstable_by(half, f32::total_cmp).1 }
}
