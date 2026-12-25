//! Pictures that are made up of areas, for the tests of every implementation.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    /// The side of the fields of the areas.
    pub field: usize,
    pub width: u32,
    pub height: u32,
    /// Each lies over those before it.
    pub areas: Vec<Area>,
}

/// A chequerboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Area {
    pub name: String,
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
    pub colors: [[u8; 3]; 2],
}

pub fn area(name: &str, [left, top, width, height]: [usize; 4], colors: [[u8; 3]; 2]) -> Area {
    Area { name: name.into(), left, top, width, height, colors }
}

impl Scene {
    pub fn color(&self, column: usize, row: usize) -> [u8; 3] {
        let within = |start: usize, length: usize, at: usize| (start..start + length).contains(&at);
        let area =
            self.areas.iter().rfind(|area| within(area.left, area.width, column) && within(area.top, area.height, row));
        area.map_or([0; 3], |area| area.colors[(column / self.field + row / self.field) % 2])
    }

    pub fn pixels(&self) -> Vec<u8> {
        (0..self.height as usize)
            .flat_map(|row| (0..self.width as usize).flat_map(move |column| self.color(column, row)))
            .collect()
    }
}

/// The colour at a place in the pixels of a picture of this `width`.
pub fn at(pixels: &[u8], width: u32, [column, row]: [usize; 2]) -> [u8; 3] {
    pixels.as_chunks::<3>().0[row * width as usize + column]
}
