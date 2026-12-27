//! Pictures and amounts for the tests.

use elea_detail::{Amounts, Detail};

pub type Rgb = [u16; 3];

pub const NOTHING: Amounts = Amounts { sharpness: 0.0, radius: 1.0, protection: 30.0, noise: 0.0, color_noise: 0.0 };
pub const ALL: Amounts = Amounts { sharpness: 60.0, noise: 55.0, color_noise: 60.0, ..NOTHING };

/// Rows of `width` colours in 16 bits.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgb>,
}

impl Picture {
    /// Of what `color` says about each column and row, in steps of 255.
    pub fn new((width, height): (usize, usize), color: impl Fn(usize, usize) -> [f64; 3]) -> Self {
        let pixel = |index: usize| color(index % width, index / width).map(|value| (value * 257.0).round() as u16);
        Self { width, height, pixels: (0..width * height).map(pixel).collect() }
    }

    pub fn drawn(&self, amounts: &Amounts) -> Self {
        self.drawn_at(amounts, 1.0)
    }

    /// As a copy of a photo that is `scale` times as large.
    pub fn drawn_at(&self, amounts: &Amounts, scale: f64) -> Self {
        let detail = Detail::new(amounts, scale).expect("something to do");
        Self { pixels: detail.draw(&self.pixels, self.width), ..*self }
    }

    pub fn at(&self, column: usize, row: usize) -> [f64; 3] {
        self.pixels[row * self.width + column].map(|value| f64::from(value) / 257.0)
    }

    /// What `of` says about the colours of a part: its mean, and how far it is from that in general.
    pub fn spread(&self, columns: std::ops::Range<usize>, of: fn([f64; 3]) -> f64) -> (f64, f64) {
        let values: Vec<_> =
            (0..self.height).flat_map(|row| columns.clone().map(move |column| of(self.at(column, row)))).collect();
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let power = values.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / values.len() as f64;
        (mean, power.sqrt())
    }

    /// Half as large, with the mean of two by two.
    pub fn halved(&self) -> Self {
        Self::new((self.width / 2, self.height / 2), |column, row| {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| self.at(2 * column + x, 2 * row + y));
            std::array::from_fn(|channel| four.iter().map(|color| color[channel]).sum::<f64>() / 4.0)
        })
    }

    /// How far the lights of two pictures are apart in general.
    pub fn off(&self, other: &Self) -> f64 {
        let power = self.pixels.iter().zip(&other.pixels).map(|(one, other)| {
            let light = |pixel: &Rgb| light(pixel.map(|value| f64::from(value) / 257.0));
            (light(one) - light(other)).powi(2)
        });
        (power.sum::<f64>() / self.pixels.len() as f64).sqrt()
    }
}

pub fn light([red, green, blue]: [f64; 3]) -> f64 {
    0.299 * red + 0.587 * green + 0.114 * blue
}

/// How red it is.
pub fn red(color: [f64; 3]) -> f64 {
    color[0] - light(color)
}

/// Grain as strong as 1 in general, the same every time. Each `kind` is another one.
pub fn grain(column: usize, row: usize, kind: u32) -> f64 {
    let even = |more: u32| {
        let mut value = (column as u32).wrapping_mul(0x9E37_79B1)
            ^ (row as u32).wrapping_mul(0x85EB_CA77)
            ^ (4 * kind + more).wrapping_mul(0xC2B2_AE3D);
        value = (value ^ (value >> 15)).wrapping_mul(0x2C1B_3C6D);
        value = (value ^ (value >> 12)).wrapping_mul(0x297A_2D39);
        f64::from(value ^ (value >> 15)) / f64::from(u32::MAX) - 0.5
    };
    // Four together are nearly a bell.
    (0..4).map(even).sum::<f64>() * 3.0_f64.sqrt()
}

/// A colour with grain that is as strong in each channel.
pub fn grainy(color: [f64; 3], strength: f64, column: usize, row: usize) -> [f64; 3] {
    std::array::from_fn(|channel| (color[channel] + strength * grain(column, row, channel as u32)).clamp(0.0, 255.0))
}
