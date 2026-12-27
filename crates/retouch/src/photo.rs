//! Where the pixels come from.

/// A colour as the file has it, from 0 to 65535; one of 8 bits is 257 times as much.
pub type Rgb = [u16; 3];

/// Whole pixels of a photo, up to but without `right` and `bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Area {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Area {
    #[must_use]
    pub fn whole((right, bottom): (u32, u32)) -> Self {
        Self { left: 0, top: 0, right, bottom }
    }

    #[must_use]
    pub fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    #[must_use]
    pub fn width(self) -> u32 {
        self.right.saturating_sub(self.left)
    }

    #[must_use]
    pub fn height(self) -> u32 {
        self.bottom.saturating_sub(self.top)
    }

    /// What both have, which may be empty.
    #[must_use]
    pub fn within(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    /// The least one that has both.
    pub(crate) fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// Where the pixels of a part of it are among its own, counted row by row.
    pub(crate) fn indices(self, part: Self) -> impl Iterator<Item = usize> {
        (part.top..part.bottom).flat_map(move |row| {
            let start = (row - self.top) as usize * self.width() as usize;
            (part.left..part.right).map(move |column| start + (column - self.left) as usize)
        })
    }

    pub(crate) fn pixels(self) -> usize {
        self.width() as usize * self.height() as usize
    }
}

/// A photo as its file is displayed, of which parts can be read.
pub trait Photo: Sync {
    type Error: Send;

    fn size(&self) -> (u32, u32);

    /// The pixels of an area that lies in the photo, row by row.
    fn read(&self, area: Area) -> Result<Vec<Rgb>, Self::Error>;
}

/// A photo in memory.
#[derive(Debug, Clone)]
pub struct Picture {
    size: (u32, u32),
    pixels: Vec<Rgb>,
}

impl Picture {
    /// Of pixels row by row; `None` when they are not as many as the size says, or none.
    #[must_use]
    pub fn new(size: (u32, u32), pixels: Vec<Rgb>) -> Option<Self> {
        (!pixels.is_empty() && pixels.len() == Area::whole(size).pixels()).then_some(Self { size, pixels })
    }

    /// The same of bytes, `channels` of them a pixel, which begin with red, green and blue.
    #[must_use]
    pub fn of_bytes(size: (u32, u32), channels: usize, bytes: &[u8]) -> Option<Self> {
        Self::new(size, colors(bytes, channels))
    }

    /// A smaller one with a longer side of `long` pixels, or the same if it has no more.
    #[must_use]
    pub fn reduced(&self, long: u32) -> Self {
        let (width, height) = self.size;
        let longer = width.max(height);
        if longer <= long {
            return self.clone();
        }
        let side = |side: u32| (u64::from(side) * u64::from(long) / u64::from(longer)).max(1) as u32;
        let (small_width, small_height) = (side(width), side(height));
        let part = |index: u32, small: u32, side: u32| (u64::from(index) * u64::from(side) / u64::from(small)) as u32;
        let mut pixels = Vec::with_capacity(Area::whole((small_width, small_height)).pixels());
        for row in 0..small_height {
            let (top, bottom) = (part(row, small_height, height), part(row + 1, small_height, height));
            for column in 0..small_width {
                let (left, right) = (part(column, small_width, width), part(column + 1, small_width, width));
                let area = Area { left, top, right, bottom };
                let mut sum = [0_u64; 3];
                self.rows(area).flatten().for_each(|pixel| add(&mut sum, *pixel));
                pixels.push(sum.map(|sum| (sum / area.pixels() as u64) as u16));
            }
        }
        Self { size: (small_width, small_height), pixels }
    }

    pub(crate) fn rows(&self, area: Area) -> impl Iterator<Item = &[Rgb]> {
        let at = |row: u32, column: u32| row as usize * self.size.0 as usize + column as usize;
        (area.top..area.bottom).map(move |row| &self.pixels[at(row, area.left)..at(row, area.right)])
    }
}

impl Photo for Picture {
    type Error = std::convert::Infallible;

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn read(&self, area: Area) -> Result<Vec<Rgb>, Self::Error> {
        let mut pixels = Vec::with_capacity(area.pixels());
        self.rows(area).for_each(|row| pixels.extend_from_slice(row));
        Ok(pixels)
    }
}

/// The colours of pixels of 8 bits, `channels` of them each, which begin with red, green and blue.
#[must_use]
pub fn colors(bytes: &[u8], channels: usize) -> Vec<Rgb> {
    let wide = |value: u8| u16::from(value) * 257;
    bytes.chunks_exact(channels.max(3)).map(|pixel| [pixel[0], pixel[1], pixel[2]].map(wide)).collect()
}

/// Colours as pixels of 8 bits without anything transparent: red, green, blue and alpha.
#[must_use]
pub fn rgba(colors: &[Rgb]) -> Vec<u8> {
    let narrow = |value: u16| ((u32::from(value) + 128) / 257) as u8;
    colors.iter().flat_map(|color| [narrow(color[0]), narrow(color[1]), narrow(color[2]), u8::MAX]).collect()
}

fn add(sum: &mut [u64; 3], pixel: Rgb) {
    sum.iter_mut().zip(pixel).for_each(|(sum, value)| *sum += u64::from(value));
}

/// A part of a photo. Beyond the edges of that the outermost pixels are repeated.
pub struct Cutout {
    left: i64,
    top: i64,
    width: usize,
    pixels: Vec<Rgb>,
}

impl Cutout {
    /// Of `width` x `height` pixels, at least one.
    pub fn read<P: Photo>(photo: &P, start: [i64; 2], size: [usize; 2]) -> Result<Self, P::Error> {
        let inside = Self::inside(photo, start, size)?;
        let ([left, top], [width, height]) = (start, size);
        if inside.pixels.len() == width * height {
            return Ok(inside);
        }
        let places =
            (top..top + height as i64).flat_map(|row| (left..left + width as i64).map(move |column| [column, row]));
        let mut pixels = Vec::with_capacity(width * height);
        pixels.extend(places.map(|place| inside.nearest(place)));
        Ok(Self { left, top, width, pixels })
    }

    /// Only what of it is in the photo, at least the pixels that are nearest to it.
    pub fn inside<P: Photo>(photo: &P, start: [i64; 2], size: [usize; 2]) -> Result<Self, P::Error> {
        let area = Self::area(photo.size(), start, size);
        let pixels = photo.read(area)?;
        Ok(Self { left: i64::from(area.left), top: i64::from(area.top), width: area.width() as usize, pixels })
    }

    /// What is read for it of a photo.
    pub fn area((photo_width, photo_height): (u32, u32), [left, top]: [i64; 2], [width, height]: [usize; 2]) -> Area {
        let inside = |at: i64, side: u32| at.clamp(0, i64::from(side) - 1) as u32;
        Area {
            left: inside(left, photo_width),
            top: inside(top, photo_height),
            right: inside(left + width as i64 - 1, photo_width) + 1,
            bottom: inside(top + height as i64 - 1, photo_height) + 1,
        }
    }

    fn index(&self, [column, row]: [i64; 2]) -> usize {
        (row - self.top) as usize * self.width + (column - self.left) as usize
    }

    /// The pixel that is closest to a place.
    fn nearest(&self, [column, row]: [i64; 2]) -> Rgb {
        let height = self.pixels.len() / self.width;
        self.at([
            column.clamp(self.left, self.left + self.width as i64 - 1),
            row.clamp(self.top, self.top + height as i64 - 1),
        ])
    }

    /// The pixel of a column and row of the photo.
    pub fn at(&self, at: [i64; 2]) -> Rgb {
        self.pixels[self.index(at)]
    }

    /// What a pixel has more than the mean of nine that are `apart`, of which it is the middle one.
    pub fn grain(&self, at: [i64; 2], apart: i64) -> [f32; 3] {
        let (index, across, down) = (self.index(at), apart as usize, apart as usize * self.width);
        let mut sum = [0_u32; 3];
        for row in [index - down, index, index + down] {
            for [red, green, blue] in [row - across, row, row + across].map(|index| self.pixels[index]) {
                sum = [sum[0] + u32::from(red), sum[1] + u32::from(green), sum[2] + u32::from(blue)];
            }
        }
        let own = self.pixels[index];
        std::array::from_fn(|channel| f32::from(own[channel]) - sum[channel] as f32 / 9.0)
    }

    /// The mean of a square that reaches `half` pixels from one in each direction, of 81 of its pixels at most.
    pub fn mean(&self, [column, row]: [i64; 2], half: i64) -> [f32; 3] {
        let steps = half.clamp(1, 4);
        let mut sum = [0.0_f32; 3];
        for down in -steps..=steps {
            for across in -steps..=steps {
                let pixel = self.nearest([column + across * half / steps, row + down * half / steps]);
                sum.iter_mut().zip(pixel).for_each(|(sum, value)| *sum += f32::from(value));
            }
        }
        sum.map(|sum| sum / (2 * steps + 1).pow(2) as f32)
    }

    /// Its colours summed up, for means of squares of any size.
    pub fn sums(&self) -> Corners {
        let (columns, rows) = (self.width, self.pixels.len() / self.width);
        let mut sums = vec![[0_u32; 3]; (columns + 1) * (rows + 1)];
        for (index, pixels) in self.pixels.chunks_exact(columns).enumerate() {
            let (above, below) = sums[index * (columns + 1)..].split_at_mut(columns + 1);
            let mut sum = [0_u32; 3];
            for ((pixel, above), below) in pixels.iter().zip(&above[1..]).zip(&mut below[1..]) {
                sum = std::array::from_fn(|channel| sum[channel].wrapping_add(u32::from(pixel[channel])));
                *below = std::array::from_fn(|channel| above[channel].wrapping_add(sum[channel]));
            }
        }
        Corners { left: self.left, top: self.top, columns: columns as i64, rows: rows as i64, sums }
    }
}

/// The sum of all pixels above and to the left of each corner. They overflow, but what a square adds may not: it has a
/// side of at most 256 pixels.
#[derive(Debug, Clone)]
pub struct Corners {
    left: i64,
    top: i64,
    columns: i64,
    rows: i64,
    sums: Vec<[u32; 3]>,
}

impl Corners {
    /// The mean of what is there of the square that reaches `half` pixels from one in each direction.
    pub fn mean(&self, [column, row]: [i64; 2], half: i64) -> [f32; 3] {
        let (column, row) = (column - self.left, row - self.top);
        let (left, right) = ((column - half).clamp(0, self.columns - 1), (column + half + 1).clamp(1, self.columns));
        let (top, bottom) = ((row - half).clamp(0, self.rows - 1), (row + half + 1).clamp(1, self.rows));
        let share = (((right - left) * (bottom - top)) as f32).recip();
        let corner = |column: i64, row: i64| self.sums[(row * (self.columns + 1) + column) as usize];
        let (above, below) = ([corner(left, top), corner(right, top)], [corner(left, bottom), corner(right, bottom)]);
        std::array::from_fn(|channel| {
            let sum = below[1][channel]
                .wrapping_sub(below[0][channel])
                .wrapping_sub(above[1][channel])
                .wrapping_add(above[0][channel]);
            sum as f32 * share
        })
    }
}

/// How far the pixels go that a disc has some of.
fn disc_reach(radius: f64) -> f64 {
    (radius + 0.5).max(1.0)
}

/// What is read of a photo for the [`disc`] around a place.
pub fn disc_area((width, height): (u32, u32), [x, y]: [f64; 2], radius: f64) -> Area {
    let (x, y, reach) = (x - 0.5, y - 0.5, disc_reach(radius));
    let along = |at: f64, side: u32| {
        let last = f64::from(side - 1);
        ((at - reach).ceil().clamp(0.0, last) as u32, (at + reach).floor().clamp(0.0, last) as u32 + 1)
    };
    let ((left, right), (top, bottom)) = (along(x, width), along(y, height));
    Area { left, top, right, bottom }
}

/// The mean colour of a disc around a place in pixels, of what of it is in the photo.
pub fn disc<P: Photo>(photo: &P, place: [f64; 2], radius: f64) -> Result<[f32; 3], P::Error> {
    let area = disc_area(photo.size(), place, radius);
    let Area { left, top, right, bottom } = area;
    let pixels = photo.read(area)?;
    let [x, y] = place.map(|at| (at - 0.5) as f32);
    let reach = disc_reach(radius) as f32;
    let (mut sum, mut all) = ([0.0; 3], 0.0);
    for (row, pixels) in (top..bottom).zip(pixels.chunks_exact(area.width() as usize)) {
        let down = row as f32 - y;
        let mut of_row = [0.0_f32; 4];
        for (column, pixel) in (left..right).zip(pixels) {
            let across = column as f32 - x;
            // No less than a trace, so that a place right at the edge has a mean, too.
            let part = (reach - (across * across + down * down).sqrt()).clamp(1e-6, 1.0);
            for channel in 0..3 {
                of_row[channel] += part * f32::from(pixel[channel]);
            }
            of_row[3] += part;
        }
        sum = std::array::from_fn(|channel| sum[channel] + f64::from(of_row[channel]));
        all += f64::from(of_row[3]);
    }
    Ok(sum.map(|sum| (sum / all) as f32))
}
