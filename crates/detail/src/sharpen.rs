//! Sharpening.

use crate::planes::Plane;

/// How often the difference from the blurred copy is added at most.
const MOST: f64 = 3.0;
/// How much of that a smaller copy gets, as a power of its size. What the photo shows made smaller is less than what
/// sharpening makes of a smaller photo.
const LESS: f64 = 0.4;
/// Below this much contrast an area is smooth, without any protection and what that adds at most, in steps of 255.
const SMOOTH: [f64; 2] = [0.35, 3.2];
/// Where it is no longer smooth at all, as a multiple of that and beyond.
const ROUGH: [f32; 2] = [2.2, 0.5];
/// How far beyond its neighbours a pixel may get, as a part of how far these are apart, and in steps of 255.
const BEYOND: [f32; 2] = [0.12, 1.0];
/// A blur by less than so much of a pixel is none.
const NONE: f64 = 0.2;
/// How far the contrast around a pixel is judged.
const CONTRAST: usize = 2;
/// How far a bell reaches, in widths of it.
const REACH: f64 = 3.0;
/// Into how many parts a pixel is cut for the mean of the bell in it: narrow ones would be wrong at its middle alone.
const PARTS: usize = 9;

#[derive(Debug, Clone, PartialEq)]
pub struct Sharpening {
    amount: f32,
    /// Below the first contrast nothing gets sharper, from the second on all of it.
    contrast: [f32; 2],
    /// The blur, from the middle to one side.
    bell: Vec<f32>,
}

impl Sharpening {
    /// `amount` and `protection` go from 0 to 1.
    pub fn new(amount: f64, radius: f64, protection: f64, scale: f64) -> Option<Self> {
        let width = radius * scale;
        if amount <= 0.0 || width < NONE {
            return None;
        }
        let smooth = (SMOOTH[0] + SMOOTH[1] * protection) as f32;
        Some(Self {
            amount: (MOST * amount * scale.powf(LESS)) as f32,
            contrast: [smooth, ROUGH[0] * smooth + ROUGH[1]],
            bell: bell(width),
        })
    }

    /// How many pixels around one it goes by.
    pub fn around(&self) -> usize {
        self.bell.len() - 1 + CONTRAST
    }

    pub fn apply(&self, plane: &mut Plane) {
        let source = plane.clone();
        let mut off = source.clone();
        off.subtract(&self.blurred(&source));
        let mut power = off.clone();
        for value in power.values_mut() {
            *value *= *value;
        }
        let power = power.averaged::<CONTRAST>();
        let [smooth, rough] = self.contrast;
        for row in 0..source.height {
            let near = [row.saturating_sub(1), row, (row + 1).min(source.height - 1)].map(|row| source.row(row));
            let line = plane.row_mut(row).iter_mut().zip(off.row(row)).zip(power.row(row));
            for (column, ((value, off), power)) in line.enumerate() {
                let part = ((power.sqrt() - smooth) / (rough - smooth)).clamp(0.0, 1.0);
                if part == 0.0 {
                    continue;
                }
                let columns = column.saturating_sub(1)..(column + 2).min(source.width);
                let around = near.iter().flat_map(|row| &row[columns.clone()]);
                let (least, most) =
                    around.fold((f32::MAX, f32::MIN), |(least, most), near| (least.min(*near), most.max(*near)));
                let room = BEYOND[0] * (most - least) + BEYOND[1];
                let sharper = *value + self.amount * part * part * (3.0 - 2.0 * part) * off;
                *value = sharper.max(least - room).min(most + room);
            }
        }
    }

    fn blurred(&self, plane: &Plane) -> Plane {
        let reach = self.bell.len() - 1;
        let mut blurred = Plane::empty(plane.width, plane.height);
        let mut line = vec![0.0; plane.width + 2 * reach];
        for row in 0..plane.height {
            line.fill(0.0);
            for (place, near) in (row..=row + 2 * reach).enumerate() {
                let source = plane.row(near.saturating_sub(reach).min(plane.height - 1));
                let part = self.bell[place.abs_diff(reach)];
                for (sum, value) in line[reach..].iter_mut().zip(source) {
                    *sum += part * value;
                }
            }
            let (first, last) = (line[reach], line[reach + plane.width - 1]);
            line[..reach].fill(first);
            line[reach + plane.width..].fill(last);
            let result = blurred.row_mut(row);
            for place in 0..=2 * reach {
                let part = self.bell[place.abs_diff(reach)];
                for (sum, value) in result.iter_mut().zip(&line[place..]) {
                    *sum += part * value;
                }
            }
        }
        blurred
    }
}

/// How much of each pixel a blur takes that is `width` wide, from the middle on. All of both sides together are 1.
fn bell(width: f64) -> Vec<f32> {
    let reach = (REACH * width).ceil() as usize;
    let height = |place: usize| -> f64 {
        let at = |part: usize| (place as f64 + (part as f64 + 0.5) / PARTS as f64 - 0.5) / width;
        (0..PARTS).map(|part| (-0.5 * at(part).powi(2)).exp()).sum()
    };
    let heights: Vec<f64> = (0..=reach).map(height).collect();
    let all = heights[0] + 2.0 * heights[1..].iter().sum::<f64>();
    heights.iter().map(|height| (height / all) as f32).collect()
}
