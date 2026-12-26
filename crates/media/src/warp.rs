//! Drawing a picture as a projective map shows it: turned, mirrored and in perspective, sampled once.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use elea_protocol::Projection;

use crate::error::Error;
use crate::raster::{Depth, HEADER, MAX_METADATA, Raster, unexpected};

/// The sides of the parts that are drawn one at a time. Each thread holds what one of them shows.
const TILE: u32 = 256;
/// How far a pixel reaches at most where the picture gets smaller, in the pixels it would take there otherwise. The
/// steepest perspective makes parts of a photo 2.2 times smaller.
const WIDEST: f64 = 4.0;
/// The most pixels of a row or column that one pixel is made of: twice [`WIDEST`] to either side.
const TAPS: usize = 17;

impl Raster {
    /// Draws `size` pixels into `target`, a new file in the same format with the same metadata. The centre of each shows
    /// the point of `picture` that `source` leads to, and the outermost pixels go on outside of it. Takes pictures of
    /// one, three or four channels without transparency.
    pub fn draw(
        self,
        picture: &Path,
        source: &Projection,
        size: (u32, u32),
        target: &Path,
        threads: usize,
    ) -> Result<(), Error> {
        let depth = self.depth.ok_or_else(|| unexpected("not a picture of whole numbers"))?;
        let mut file = File::open(picture)?;
        let drawing = Drawing { raster: self, depth, source, size };
        let out = drawing.begin(&mut file, target)?;
        match self.channels {
            1 => drawing.draw::<1>(&file, &out, threads)?,
            3 => drawing.draw::<3>(&file, &out, threads)?,
            4 => drawing.draw::<4>(&file, &out, threads)?,
            _ => return Err(unexpected("not a picture in grey or colour")),
        }
        Ok(())
    }
}

struct Drawing<'a> {
    raster: Raster,
    depth: Depth,
    source: &'a Projection,
    size: (u32, u32),
}

/// A part of a picture, decoded.
struct Part {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    samples: Vec<f32>,
}

/// What a pixel takes from a row or column: the first of its pixels, which may lie outside the picture, and by how much
/// it takes each.
struct Taps {
    first: i64,
    count: usize,
    weights: [f32; TAPS],
}

impl Drawing<'_> {
    /// The file for the picture, with all but the pixels.
    fn begin(&self, file: &mut File, target: &Path) -> io::Result<File> {
        let mut header = [0; 64];
        file.read_exact_at(&mut header, 0)?;
        header[4..8].copy_from_slice(&self.size.0.to_ne_bytes());
        header[8..12].copy_from_slice(&self.size.1.to_ne_bytes());
        let mut out = File::create_new(target)?;
        out.write_all_at(&header, 0)?;
        out.seek(SeekFrom::Start(HEADER + self.row() * u64::from(self.size.1)))?;
        file.seek(SeekFrom::Start(HEADER + self.raster.row() * u64::from(self.raster.height)))?;
        io::copy(&mut file.take(MAX_METADATA), &mut out)?;
        Ok(out)
    }

    /// The bytes of a row that is drawn.
    fn row(&self) -> u64 {
        u64::from(self.size.0) * self.raster.pixel_size()
    }

    fn draw<const CHANNELS: usize>(&self, file: &File, out: &File, threads: usize) -> io::Result<()> {
        let (across, down) = (self.size.0.div_ceil(TILE), self.size.1.div_ceil(TILE));
        let next = AtomicU64::new(0);
        let work = || -> io::Result<()> {
            let mut part = Part { left: 0, top: 0, width: 0, height: 0, samples: Vec::new() };
            let (mut bytes, mut line) = (Vec::new(), Vec::new());
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= u64::from(across) * u64::from(down) {
                    return Ok(());
                }
                let place = |index: u64| u32::try_from(index).map(|index| index * TILE).map_err(io::Error::other);
                let (left, top) = (place(index % u64::from(across))?, place(index / u64::from(across))?);
                let (right, bottom) =
                    (left.saturating_add(TILE).min(self.size.0), top.saturating_add(TILE).min(self.size.1));
                let widest = self.read((left, top, right, bottom), file, &mut part, &mut bytes)?;
                for y in top..bottom {
                    line.clear();
                    for x in left..right {
                        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                        self.write(&mut line, part.sample::<CHANNELS>(&self.raster, self.source, (x, y), widest));
                    }
                    let start = u64::from(y) * self.row() + u64::from(left) * self.raster.pixel_size();
                    out.write_all_at(&line, HEADER + start)?;
                }
            }
        };
        std::thread::scope(|scope| {
            let running: Vec<_> = (0..threads.max(1)).map(|_| scope.spawn(work)).collect();
            running.into_iter().try_for_each(|thread| {
                thread.join().unwrap_or_else(|_| Err(io::Error::other("a thread that draws a picture panicked")))
            })
        })
    }

    /// Reads what the pixels from `left`, `top` to before `right`, `bottom` show and says how far each of them may reach
    /// for that to be enough.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "kept within the sides of the picture, which are whole numbers of 32 bits"
    )]
    fn read(
        &self,
        (left, top, right, bottom): (u32, u32, u32, u32),
        file: &File,
        part: &mut Part,
        bytes: &mut Vec<u8>,
    ) -> io::Result<(f64, f64)> {
        let sides = [(left, top), (right, top), (left, bottom), (right, bottom)];
        // Straight lines stay straight, so everything between the corners is between where they lead.
        let corners = sides.map(|(x, y)| self.source.point(f64::from(x), f64::from(y)));
        let reaches = sides.map(|(x, y)| reach(self.source, (f64::from(x), f64::from(y))));
        // The reach changes little within so few pixels, but need not be the furthest in a corner.
        let furthest = |reaches: [f64; 4]| (reaches.into_iter().fold(1.0, f64::max) * 1.05).min(WIDEST);
        let widest = (furthest(reaches.map(|reach| reach.0)), furthest(reaches.map(|reach| reach.1)));
        let along = |places: [f64; 4], reach: f64, side: u32| {
            let last = f64::from(side - 1);
            let from = (places.into_iter().fold(f64::MAX, f64::min) - 2.0 * reach - 1.0).clamp(0.0, last);
            let to = (places.into_iter().fold(f64::MIN, f64::max) + 2.0 * reach + 1.0).clamp(0.0, last);
            (from as u32, to as u32 - from as u32 + 1)
        };
        (part.left, part.width) = along(corners.map(|corner| corner.0), widest.0, self.raster.width);
        (part.top, part.height) = along(corners.map(|corner| corner.1), widest.1, self.raster.height);
        let line = u64::from(part.width) * self.raster.pixel_size();
        bytes.resize(usize::try_from(line).map_err(io::Error::other)?, 0);
        part.samples.clear();
        for y in part.top..part.top + part.height {
            let start = u64::from(y) * self.raster.row() + u64::from(part.left) * self.raster.pixel_size();
            file.read_exact_at(bytes, HEADER + start)?;
            match self.depth {
                Depth::Eight => part.samples.extend(bytes.iter().map(|&level| f32::from(level))),
                Depth::Sixteen => {
                    let levels = bytes.as_chunks::<2>().0;
                    part.samples.extend(levels.iter().map(|&level| f32::from(u16::from_ne_bytes(level))));
                }
            }
        }
        Ok(widest)
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to what the numbers hold")]
    fn write<const CHANNELS: usize>(&self, line: &mut Vec<u8>, pixel: [f32; CHANNELS]) {
        match self.depth {
            Depth::Eight => line.extend(pixel.map(|level| (level + 0.5).clamp(0.0, 255.0) as u8)),
            Depth::Sixteen => {
                for level in pixel {
                    line.extend(((level + 0.5).clamp(0.0, 65535.0) as u16).to_ne_bytes());
                }
            }
        }
    }
}

/// How many pixels of the picture lie between two that are drawn there, at least one: along its rows and its columns.
fn reach(source: &Projection, (x, y): (f64, f64)) -> (f64, f64) {
    let [across, down] = source.slopes(x, y).map(|[right, down]| (right * right + down * down).sqrt().max(1.0));
    (across, down)
}

impl Part {
    /// The pixel drawn at `place`, sampled with a bicubic filter that covers as much as the pixel does.
    fn sample<const CHANNELS: usize>(
        &self,
        raster: &Raster,
        source: &Projection,
        place: (f64, f64),
        widest: (f64, f64),
    ) -> [f32; CHANNELS] {
        let (x, y) = source.point(place.0, place.1);
        let reach = reach(source, place);
        let (across, down) = (Taps::new(x, reach.0.min(widest.0)), Taps::new(y, reach.1.min(widest.1)));
        let (pixels, _) = self.samples.as_chunks::<CHANNELS>();
        let width = self.width as usize;
        let mut sum = [0.0; CHANNELS];
        let mut add = |along: [f32; CHANNELS], by: f32| {
            for (sum, along) in sum.iter_mut().zip(along) {
                *sum += along * by;
            }
        };
        if let (Some(left), Some(top)) = (across.within(self.left, self.width), down.within(self.top, self.height)) {
            let lines = pixels[top * width..].chunks_exact(width);
            for (line, by) in lines.zip(down.weights()) {
                add(weighted(&line[left..left + across.count], across.weights()), *by);
            }
        } else {
            let columns = across.places(raster.width, self.left, self.width);
            let rows = down.places(raster.height, self.top, self.height);
            for (row, by) in rows.iter().zip(down.weights()) {
                let line = &pixels[row * width..][..width];
                let taken = columns.map(|column| line[column]);
                add(weighted(&taken[..across.count], across.weights()), *by);
            }
        }
        sum
    }
}

fn weighted<const CHANNELS: usize>(pixels: &[[f32; CHANNELS]], weights: &[f32]) -> [f32; CHANNELS] {
    pixels.iter().zip(weights).fold([0.0; CHANNELS], |mut sum, (pixel, by)| {
        for (sum, level) in sum.iter_mut().zip(pixel) {
            *sum += level * by;
        }
        sum
    })
}

impl Taps {
    #[expect(clippy::cast_possible_truncation, reason = "far fewer pixels than either type counts")]
    fn new(at: f64, reach: f64) -> Self {
        // From here on pixels are counted from their centres.
        let at = at - 0.5;
        let first = (at - 2.0 * reach).floor() + 1.0;
        let mut taps = Self { first: first as i64, count: 0, weights: [0.0; TAPS] };
        let step = reach.recip();
        let mut distance = (first - at) * step;
        let mut whole = 0.0;
        for weight in &mut taps.weights {
            if distance >= 2.0 {
                break;
            }
            *weight = bicubic(distance.abs()) as f32;
            whole += *weight;
            taps.count += 1;
            distance += step;
        }
        let share = whole.recip();
        for weight in &mut taps.weights[..taps.count] {
            *weight *= share;
        }
        taps
    }

    fn weights(&self) -> &[f32] {
        &self.weights[..self.count]
    }

    /// The first of the pixels in a part of `length` pixels from `start` on, if that holds all of them.
    fn within(&self, start: u32, length: u32) -> Option<usize> {
        let first = usize::try_from(self.first - i64::from(start)).ok()?;
        (first + self.count <= length as usize).then_some(first)
    }

    /// The pixels in a part of `length` pixels from `start` on, of a picture of `side` pixels, whose outermost go on.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the part")]
    fn places(&self, side: u32, start: u32, length: u32) -> [usize; TAPS] {
        let (first, last) = (i64::from(start), i64::from(start) + i64::from(length) - 1);
        let mut at = self.first;
        std::array::from_fn(|_| {
            let place = at.clamp(0, i64::from(side) - 1).clamp(first, last) - first;
            at += 1;
            place as usize
        })
    }
}

/// The filter of Catmull and Rom, as vips has it.
fn bicubic(distance: f64) -> f64 {
    if distance < 1.0 {
        (1.5 * distance - 2.5) * distance * distance + 1.0
    } else {
        ((-0.5 * distance + 2.5) * distance - 4.0) * distance + 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file as vips writes them, of a picture whose numbers are all different from those around them.
    fn picture(path: &Path, (width, height, channels): (u32, u32, u32), deep: bool) -> Raster {
        let format = if deep { 2_u32 } else { 0 };
        let numbers = [width, height, channels, 0, format, 0, if channels == 1 { 1 } else { 22 }];
        let mut bytes = vec![0xb6, 0xa6, 0xf2, 0x08];
        bytes.extend(numbers.iter().flat_map(|number| number.to_ne_bytes()));
        bytes.resize(64, 7);
        for index in 0..width * height * channels {
            let level = u8::try_from(index * 37 % 251).expect("small");
            if deep { bytes.extend((u16::from(level) * 257).to_ne_bytes()) } else { bytes.push(level) }
        }
        bytes.extend(b"<metadata/>");
        std::fs::write(path, bytes).expect("writable");
        Raster::read(path).expect("a picture")
    }

    fn drawn(raster: Raster, dir: &Path, source: &Projection, size: (u32, u32), threads: usize) -> Vec<u8> {
        let target = dir.join("drawn.v");
        raster.draw(&dir.join("photo.v"), source, size, &target, threads).expect("drawn");
        let drawn = std::fs::read(&target).expect("readable");
        std::fs::remove_file(target).expect("removed");
        drawn
    }

    #[test]
    fn a_map_that_changes_nothing_copies_the_picture_and_what_is_known_of_it() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("photo.v");
        for channels in [1, 3, 4] {
            for deep in [false, true] {
                let raster = picture(&path, (300, 270, channels), deep);
                let whole = drawn(raster, dir.path(), &Projection::shift(0.0, 0.0), (300, 270), 3);
                assert!(whole == std::fs::read(&path).expect("readable"), "{raster:?}");
                let part = drawn(raster, dir.path(), &Projection::shift(20.0, 10.0), (17, 9), 1);
                let from = 64 + 10 * raster.row() + 20 * raster.pixel_size();
                let from = usize::try_from(from).expect("small");
                let length = usize::try_from(17 * raster.pixel_size()).expect("small");
                assert_eq!(part[64..64 + length], std::fs::read(&path).expect("readable")[from..from + length]);
                assert!(part.ends_with(b"<metadata/>"));
            }
        }
    }

    #[test]
    fn it_is_the_same_with_any_number_of_threads() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let raster = picture(&dir.path().join("photo.v"), (600, 500, 3), false);
        let source = elea_protocol::Perspective { vertical: 100.0, horizontal: -60.0 }.way_back(600.0, 500.0);
        let one = drawn(raster, dir.path(), &source, (600, 500), 1);
        assert!([2, 5].into_iter().all(|threads| drawn(raster, dir.path(), &source, (600, 500), threads) == one));
    }

    #[test]
    fn what_no_photo_is_decoded_to_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("photo.v");
        let raster = picture(&path, (30, 20, 3), false);
        let refused = |raster: Raster| {
            let target = dir.path().join("refused.v");
            let result = raster.draw(&path, &Projection::shift(0.0, 0.0), (30, 20), &target, 1);
            drop(std::fs::remove_file(target));
            result.is_err()
        };
        assert!(refused(Raster { depth: None, ..raster }));
        assert!(refused(Raster { channels: 2, ..raster }));
    }

    #[test]
    fn a_filter_takes_all_of_a_pixel_and_no_more() {
        for (at, reach) in [(20.5, 1.0), (20.0, 1.0), (13.2, 1.7), (10.1, 4.0), (17.9, 4.0)] {
            let taps = Taps::new(at, reach);
            let weights = taps.weights();
            assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{at} {reach}");
            let first = f64::from(u32::try_from(taps.first).expect("inside"));
            let middle =
                weights.iter().fold((0.0, first + 0.5), |(sum, at), by| (sum + at * f64::from(*by), at + 1.0)).0;
            assert!((middle - at).abs() < 0.05, "{at} {reach}: {middle}");
        }
        assert_eq!(Taps::new(0.1, 1.0).places(9, 0, 5)[..4], [0, 0, 0, 1], "the outermost pixels go on");
        assert_eq!(Taps::new(8.9, 1.0).places(9, 5, 4)[..4], [2, 3, 3, 3]);
    }
}
