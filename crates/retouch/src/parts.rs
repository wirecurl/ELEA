//! Parts of a photo that is too large to have all of it at hand.

use std::collections::BTreeSet;

use crate::Spot;
use crate::heal::tell_read;
use crate::photo::{Area, Photo, Rgb};

/// What is needed is told in squares of so many pixels, so that it is not many small parts.
const SQUARE: u32 = 64;

/// Some parts of a photo.
#[derive(Debug, Clone)]
pub struct Parts {
    size: (u32, u32),
    parts: Vec<(Area, Vec<Rgb>)>,
}

/// Something of a photo was asked for that is in none of its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing;

impl Parts {
    /// None yet of a photo of this size.
    #[must_use]
    pub fn new(size: (u32, u32)) -> Self {
        Self { size, parts: Vec::new() }
    }

    /// Adds the pixels of an area, row by row. `false` when it does not lie in the photo or has not as many.
    pub fn add(&mut self, area: Area, pixels: Vec<Rgb>) -> bool {
        let is_part = !area.is_empty() && area.within(Area::whole(self.size)) == area && area.pixels() == pixels.len();
        if is_part {
            self.parts.push((area, pixels));
        }
        is_part
    }
}

impl Photo for Parts {
    type Error = Missing;

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn read(&self, area: Area) -> Result<Vec<Rgb>, Missing> {
        let mut pixels = vec![None; area.pixels()];
        for (own, colors) in &self.parts {
            let both = own.within(area);
            if both.is_empty() {
                continue;
            }
            for (to, from) in area.indices(both).zip(own.indices(both)) {
                pixels[to] = Some(colors[from]);
            }
            if both == area {
                break;
            }
        }
        pixels.into_iter().collect::<Option<_>>().ok_or(Missing)
    }
}

/// The parts of a photo of `size` pixels that [`heal`](crate::heal()) reads to draw what is `within` an area. They do not overlap.
#[must_use]
pub fn needed(spots: &[Spot], size: (u32, u32), within: Area) -> Vec<Area> {
    let mut squares = BTreeSet::new();
    tell_read(spots, size, within, |area| {
        for row in area.top / SQUARE..area.bottom.div_ceil(SQUARE) {
            squares.extend((area.left / SQUARE..area.right.div_ceil(SQUARE)).map(|column| [row, column]));
        }
    });
    let mut areas: Vec<Area> = Vec::new();
    for [row, column] in squares {
        let (left, top) = (column * SQUARE, row * SQUARE);
        let square = Area { left, top, right: left + SQUARE, bottom: top + SQUARE }.within(Area::whole(size));
        match areas.last_mut() {
            Some(last) if last.top == square.top && last.right == square.left => last.right = square.right,
            _ => areas.push(square),
        }
    }
    areas
}
