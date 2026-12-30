//! Drawn parts of faces: eyes with a pupil of any size, and what may be taken for one, in skin of all tones and in any
//! light, as a camera keeps them.

use elea_retouch::Picture;

use crate::made::noise;

/// From very light to very dark: the ten tones of the Monk scale.
pub const TONES: [[u8; 3]; 10] = [
    [246, 237, 228],
    [243, 231, 219],
    [247, 234, 208],
    [234, 218, 186],
    [215, 189, 150],
    [160, 126, 86],
    [130, 92, 67],
    [96, 65, 52],
    [58, 49, 42],
    [41, 36, 32],
];
/// Daylight, a lamp, a candle and shade.
pub const LIGHTS: [[f64; 3]; 4] = [[1.0, 1.0, 1.0], [1.25, 1.0, 0.7], [1.6, 1.0, 0.45], [0.85, 1.0, 1.2]];
pub const RED: [[u8; 3]; 4] = [[210, 40, 45], [160, 30, 35], [120, 25, 30], [230, 90, 80]];
pub const DARK: [u8; 3] = [16, 13, 13];
pub const BROWN: [u8; 3] = [84, 52, 34];
pub const IRISES: [[u8; 3]; 5] = [BROWN, [46, 28, 20], [112, 140, 168], [104, 128, 84], [140, 110, 60]];

/// What there is in the middle of a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Thing {
    /// An eye with this pupil and this iris, whose upper lid ends so many pupils from its middle:
    /// -1.5 when it is open. The iris is so many pupils wide.
    Eye {
        pupil: [u8; 3],
        iris: [u8; 3],
        lid: f64,
        wide: f64,
    },
    /// Something round on the skin, as much of the skin's own channels, and how soft its edge is.
    Mark {
        of_skin: [f64; 3],
        soft: f64,
    },
    /// The same in a colour of its own.
    Dot([u8; 3]),
    Lips,
}

#[derive(Debug, Clone, Copy)]
#[expect(clippy::struct_excessive_bools, reason = "they have nothing to do with one another")]
pub struct Look {
    pub thing: Thing,
    pub skin: [u8; 3],
    pub light: [f64; 3],
    /// In stops.
    pub exposure: f64,
    pub has_glint: bool,
    /// Whether glasses reflect a window over a part of the eye.
    pub has_glasses: bool,
    /// Of 1.
    pub noise: f64,
    /// Whether colour is kept for every fourth pixel only.
    pub is_coarse: bool,
    /// Whether the numbers are those of Display P3.
    pub is_wide: bool,
}

impl Look {
    pub fn of(thing: Thing) -> Self {
        Self {
            thing,
            skin: TONES[4],
            light: LIGHTS[0],
            exposure: 0.0,
            has_glint: true,
            has_glasses: false,
            noise: 0.012,
            is_coarse: true,
            is_wide: false,
        }
    }
}

pub fn eye(pupil: [u8; 3]) -> Thing {
    Thing::Eye { pupil, iris: BROWN, lid: -1.5, wide: 1.75 }
}

/// A drawn picture and which of its pixels show nothing but skin, with none beside them that shows anything else.
pub struct Drawn {
    pub picture: Picture,
    pub is_skin: Vec<bool>,
}

fn linear(value: f64) -> f64 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn encoded(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

fn light_of(color: [u8; 3]) -> [f64; 3] {
    color.map(|value| linear(f64::from(value) / 255.0))
}

fn mixed(a: [f64; 3], b: [f64; 3], part: f64) -> [f64; 3] {
    std::array::from_fn(|channel| a[channel] + part.clamp(0.0, 1.0) * (b[channel] - a[channel]))
}

impl Look {
    /// What a point shows, whose place is in pupils from the middle, and whether that is skin.
    fn at(&self, x: f64, y: f64) -> ([f64; 3], bool) {
        let far = x.hypot(y);
        let shade = 1.0 - 0.03 * x + 0.02 * y;
        let skin = light_of(self.skin).map(|value| value * shade.clamp(0.4, 1.4));
        let (color, is_skin) = match self.thing {
            Thing::Eye { pupil, iris, lid, wide } => {
                let part = 1.75 / wide;
                self.eye([x * part, y * part], far, skin, (pupil, iris, lid * part))
            }
            Thing::Mark { of_skin, soft } => {
                let part = ((1.0 + soft - far) / (2.0 * soft).max(0.01)).clamp(0.0, 1.0);
                (mixed(skin, std::array::from_fn(|channel| skin[channel] * of_skin[channel]), part), true)
            }
            Thing::Dot(color) => (if far < 1.0 { light_of(color) } else { skin }, true),
            Thing::Lips => {
                let lips = [skin[0] * 0.85, skin[1] * 0.42, skin[2] * 0.42];
                let is_line = y.abs() < 0.12 && x.abs() < 3.6;
                let is_in = (x / 4.0).powi(2) + (y / 1.4).powi(2) < 1.0;
                (
                    if is_line {
                        skin.map(|value| value * 0.1)
                    } else if is_in {
                        lips
                    } else {
                        skin
                    },
                    true,
                )
            }
        };
        let is_window = self.has_glasses && (0.35..2.6).contains(&x) && (-1.9..0.3).contains(&(y + 0.3 * x));
        if is_window { (mixed(color, [0.8, 0.95, 0.9], 0.75), false) } else { (color, is_skin) }
    }

    fn eye(
        &self,
        [x, y]: [f64; 2],
        off: f64,
        skin: [f64; 3],
        (pupil, iris, lid): ([u8; 3], [u8; 3], f64),
    ) -> ([f64; 3], bool) {
        let bow = 1.0 - (x / 4.3).powi(2);
        let (upper, lower) = ((-1.7 * bow).max(lid + 0.05 * x * x), 1.45 * bow);
        if bow <= 0.0 || y < upper || y > lower {
            let is_lash = bow > -0.05 && (upper - 0.22..upper).contains(&y);
            let is_crease = bow > -0.1 && (y - (upper - 1.0)).abs() < 0.08;
            return if is_lash {
                (light_of([38, 28, 26]), false)
            } else if is_crease {
                (skin.map(|value| value * 0.6), true)
            } else {
                (skin, true)
            };
        }
        let far = x.hypot(y);
        if self.has_glint && (x + 0.35).hypot(y + 0.4) < 0.2 {
            return ([0.95; 3], false);
        }
        let shadow = 1.0 - 0.35 * (1.0 - (y - upper) / 0.8).clamp(0.0, 1.0);
        let color = if off < 1.0 {
            light_of(pupil).map(|value| value * (0.9 + 0.2 * (y + 1.0) / 2.0))
        } else if far < 1.75 {
            let rays = 1.0 + 0.15 * (x.atan2(y) * 14.0).sin();
            light_of(iris).map(|value| value * rays * if far > 1.6 { 0.6 } else { 1.0 })
        } else if x < -3.4 {
            light_of([196, 112, 102])
        } else {
            light_of([222, 212, 206])
        };
        (color.map(|value| value * shadow), false)
    }

    /// A picture of `size` pixels with a pupil of `radius` pixels at `at`.
    pub fn drawn(&self, size: (u32, u32), at: [f64; 2], radius: f64) -> Drawn {
        let (width, height) = (size.0 as usize, size.1 as usize);
        let (mut colors, mut is_skin) = (Vec::with_capacity(width * height), Vec::with_capacity(width * height));
        let more = 2.0_f64.powf(self.exposure);
        for index in 0..width * height {
            let (column, row) = ((index % width) as f64, (index / width) as f64);
            let (mut sum, mut all_skin) = ([0.0; 3], true);
            // Further out there is nothing but skin, which needs no more than one look.
            let is_plain = (column - at[0]).hypot(row - at[1]) > 6.0 * radius;
            let looks = if is_plain { 1 } else { 3 };
            for part in 0..looks * looks {
                let [right, down] = [part % looks, part / looks].map(|at| (f64::from(at) + 0.5) / f64::from(looks));
                let (color, is_skin) = self.at((column + right - at[0]) / radius, (row + down - at[1]) / radius);
                sum = std::array::from_fn(|channel| sum[channel] + color[channel] / f64::from(looks * looks));
                all_skin &= is_skin;
            }
            let [red, green, blue] = std::array::from_fn(|channel| sum[channel] * self.light[channel] * more);
            let color = if self.is_wide {
                [
                    0.8225 * red + 0.1774 * green,
                    0.0332 * red + 0.9669 * green,
                    0.0171 * red + 0.0724 * green + 0.9108 * blue,
                ]
            } else {
                [red, green, blue]
            };
            colors.push(color.map(encoded));
            is_skin.push(all_skin);
        }
        for (index, color) in colors.iter_mut().enumerate() {
            let (column, row) = ((index % width) as u32, (index / width) as u32);
            for (channel, value) in color.iter_mut().enumerate() {
                let channel = channel as u32 + 1;
                let grain = noise(column + 7919 * channel, row) + noise(column, row + 6007 * channel);
                *value = (*value + self.noise * grain * 0.9).clamp(0.0, 1.0);
            }
        }
        if self.is_coarse {
            colors = coarse(&colors, width);
        }
        let pixels = colors.iter().map(|color| color.map(|value| (value * 255.0).round() as u16 * 257)).collect();
        let alone = |index: usize| {
            let (column, row) = (index % width, index / width);
            (row.saturating_sub(2)..(row + 3).min(height)).all(|row| {
                (column.saturating_sub(2)..(column + 3).min(width)).all(|column| is_skin[row * width + column])
            })
        };
        let is_skin = (0..is_skin.len()).map(alone).collect();
        Drawn { picture: Picture::new(size, pixels).expect("as many pixels as it says"), is_skin }
    }
}

/// With the mean colour of every four pixels in each of them, whose brightness stays, as most JPEGs have it.
fn coarse(colors: &[[f64; 3]], width: usize) -> Vec<[f64; 3]> {
    let height = colors.len() / width;
    let light = |[red, green, blue]: [f64; 3]| 0.299 * red + 0.587 * green + 0.114 * blue;
    let four = |index: usize| {
        let (column, row) = (index % width / 2 * 2, index / width / 2 * 2);
        [(column, row), (column + 1, row), (column, row + 1), (column + 1, row + 1)]
            .map(|(column, row)| colors[row.min(height - 1) * width + column.min(width - 1)])
    };
    let kept = |(index, color): (usize, &[f64; 3])| {
        let mean: [f64; 3] =
            std::array::from_fn(|channel| four(index).iter().map(|color| color[channel]).sum::<f64>() / 4.0);
        let more = light(*color) - light(mean);
        mean.map(|value| (value + more).clamp(0.0, 1.0))
    };
    colors.iter().enumerate().map(kept).collect()
}
