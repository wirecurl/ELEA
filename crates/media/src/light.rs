//! The light a sensor saw, laid under the picture its camera made of it, pixel by pixel.
//!
//! It is developed in half its size: it only says by how much a place of the picture changes, and the picture keeps its
//! sharpness. Where two areas meet, light of the one laid under the other would leave a fringe, so of the light around a
//! place that counts which fits what the picture shows there.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and none below 0"
)]

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use elea_align::Warp;
use elea_color::{Areas, FullMap, FullSurvey, Lut, Rendering, Sample, Space, coded};
use elea_retouch::{Area, Photo as _};
use serde::{Deserialize, Serialize};

use crate::Media;
use crate::edit::{Steps, blocking};
use crate::error::Error;
use crate::files::{persist, private};
use crate::metadata::{Metadata, Orientation};
use crate::pixels::{Pixels, in_tiles};
use crate::raster::{Depth, HEADER, Raster};
use crate::raw::{Developed, Refusal, Scale};
use crate::raw_picture::RawProcess;
use crate::render::PREVIEW;

/// How the light for clients is saved, which has to lose nothing. Close to white one step of it is seven of the picture, and
/// a JPEG rounds away the noise that hides these.
const PREVIEW_OPTIONS: &str = "[filter=all,keep=none]";
/// The areas of a photo along its longer side that a rendering is learned from.
const AREAS: usize = 400;
/// How far the picture may be from what the rendering makes of the light in its areas, as [`elea_color::Miss`] has it.
/// Beyond, the camera changed them each in its own way, and what is around a sun that is made darker would not fit it.
const MOST_MISSED: f64 = 1.0;
/// How far light may be from the picture to fit it, in the 255 steps of a channel, and what the rest counts.
const FITTING: f32 = 12.75;
const REST: f32 = 1e-4;
/// How many rows a thread works on at a time.
const ROWS: u32 = 64;

/// How the picture a camera made comes from the sensor data of its file. It is found once for a photo and kept, so that
/// an edit of it looks the same ever after.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    warp: Warp,
    rendering: Rendering,
}

/// The sensor data behind a picture.
#[derive(Debug, Clone, Copy)]
pub struct SensorData<'a> {
    /// The camera file.
    pub raw: &'a Path,
    pub origin: &'a Origin,
}

impl Origin {
    /// How the camera made its colours of the light.
    #[must_use]
    pub fn rendering(&self) -> &Rendering {
        &self.rendering
    }
}

/// The sensor data of a file, developed for its light.
struct Half {
    picture: PathBuf,
    developed: Developed,
}

impl Media {
    /// Makes the light under the preview of `source`, a RAW of which is developed by `process`, from the sensor data of `raw`, which may be the same file: a JPEG as
    /// large as that preview, whose numbers are [coded](elea_color::coded) light instead of colours. Returns how the
    /// picture comes from the light, `known` if that is given. Fails with [`Error::Undeveloped`] when the data cannot be
    /// read or does not explain the picture.
    pub async fn render_light(
        &self,
        source: &Path,
        metadata: &Metadata,
        process: RawProcess,
        raw: &Path,
        known: Option<Origin>,
        out: &Path,
    ) -> Result<Origin, Error> {
        let work = self.work_dir()?;
        let half = Half::develop(self, raw, work.path()).await?;
        let mut steps = Steps::of(self, source, metadata, process, work.path()).await?;
        let origin = if let Some(origin) = known {
            origin
        } else {
            steps.run("autorot", &[]).await?;
            let space = steps.bring_into_known_space().await?;
            self.origin(&steps.picture, space, &half).await?
        };
        steps.run("thumbnail", &["--size=down", &PREVIEW.edge.to_string()]).await?;
        steps.bring_into_known_space().await?;
        let light = steps.light_of(&half, &origin, Depth::Eight).await?;
        let preview = work.path().join("light.png");
        Steps::on(self, light, work.path()).save_as("copy", &[], &preview, PREVIEW_OPTIONS).await?;
        persist(&preview, out, private()).await?;
        Ok(origin)
    }

    /// How `picture`, which is upright and in `space`, comes from its sensor data.
    async fn origin(&self, picture: &Path, space: Space, half: &Half) -> Result<Origin, Error> {
        let developed = half.developed;
        let warp = self.align(picture, &half.picture, &developed).await?.ok_or(Refusal::Unlike)?;
        let (picture, half) = (picture.to_owned(), half.picture.clone());
        let found = blocking(move || {
            let samples = Sight::new(&half, &developed, warp)?.compared(&picture)?;
            let camera = developed.matrix.map(|row| row.map(f64::from));
            Ok(Rendering::fitted(camera, developed.full.map(f64::from), &samples, space))
        });
        match found.await? {
            Some((rendering, miss)) if miss.areas <= MOST_MISSED => Ok(Origin { warp, rendering }),
            _ => Err(Refusal::Unlike.into()),
        }
    }
}

impl Half {
    async fn develop(media: &Media, raw: &Path, dir: &Path) -> Result<Self, Error> {
        let picture = dir.join("half.v");
        let developed = media.develop(raw, Scale::Half, &picture).await?;
        Ok(Self { picture, developed })
    }
}

impl Steps<'_> {
    /// The light under each pixel of the picture, which is upright and in a known space: a picture of the same size with
    /// coded light in three channels.
    pub async fn light(&self, data: SensorData<'_>) -> Result<PathBuf, Error> {
        let half = Half::develop(self.media, data.raw, self.dir).await?;
        let light = self.light_of(&half, data.origin, Depth::Sixteen).await?;
        tokio::fs::remove_file(&half.picture).await?;
        Ok(light)
    }

    async fn light_of(&self, half: &Half, origin: &Origin, depth: Depth) -> Result<PathBuf, Error> {
        let light = self.dir.join("light.v");
        let threads = self.media.limits.threads_awaited.get();
        let (picture, target, origin) = (self.picture.clone(), light.clone(), origin.clone());
        let (half, developed) = (half.picture.clone(), half.developed);
        blocking(move || {
            let sight = Sight::new(&half, &developed, origin.warp)?;
            let seen = sight.seen(&origin.rendering, threads)?;
            sight.lay_under(&seen, &picture, (&target, depth), threads)
        })
        .await?;
        Ok(light)
    }
}

/// A file with the light under a picture.
pub struct Codes(File);

impl Codes {
    pub fn of(light: &Path) -> io::Result<Self> {
        File::open(light).map(Self)
    }

    /// Those of `count` pixels from `first` on, counted row by row.
    pub fn read(&self, first: usize, count: usize) -> io::Result<Vec<[u16; 3]>> {
        let mut bytes = vec![0; 6 * count];
        self.0.read_exact_at(&mut bytes, HEADER + 6 * first as u64)?;
        let codes = bytes.as_chunks::<6>().0.iter();
        Ok(codes.map(|[a, b, c, d, e, f]| [[*a, *b], [*c, *d], [*e, *f]].map(u16::from_ne_bytes)).collect())
    }
}

/// Sensor data and how the picture lies on it. Places are counted from the middle, where half the longer side is 1.
struct Sight {
    pixels: Pixels,
    /// As the sensor lies.
    size: (u32, u32),
    /// Takes a place on the data to where it is once that is upright.
    turn: [[f64; 2]; 2],
    warp: Warp,
    map: FullMap,
}

/// The light in the pixels of a [`Sight`].
struct Seen {
    codes: Vec<[u16; 3]>,
    /// What the camera would have shown of them.
    shown: Vec<[u8; 3]>,
}

/// Where the middle of a pixel is.
fn place(pixel: [f64; 2], (width, height): (u32, u32)) -> [f64; 2] {
    let half = f64::from(width.max(height)) / 2.0;
    [(pixel[0] - (f64::from(width) - 1.0) / 2.0) / half, (pixel[1] - (f64::from(height) - 1.0) / 2.0) / half]
}

/// The pixel at a place, the inverse of [`place`].
fn pixel(place: [f64; 2], (width, height): (u32, u32)) -> [f64; 2] {
    let half = f64::from(width.max(height)) / 2.0;
    [place[0] * half + (f64::from(width) - 1.0) / 2.0, place[1] * half + (f64::from(height) - 1.0) / 2.0]
}

fn turn(orientation: Orientation) -> [[f64; 2]; 2] {
    match orientation {
        Orientation::Normal => [[1.0, 0.0], [0.0, 1.0]],
        Orientation::FlipHorizontal => [[-1.0, 0.0], [0.0, 1.0]],
        Orientation::Rotate180 => [[-1.0, 0.0], [0.0, -1.0]],
        Orientation::FlipVertical => [[1.0, 0.0], [0.0, -1.0]],
        Orientation::Transpose => [[0.0, 1.0], [1.0, 0.0]],
        Orientation::Rotate90 => [[0.0, -1.0], [1.0, 0.0]],
        Orientation::Transverse => [[0.0, -1.0], [-1.0, 0.0]],
        Orientation::Rotate270 => [[0.0, 1.0], [-1.0, 0.0]],
    }
}

impl Sight {
    fn new(picture: &Path, developed: &Developed, warp: Warp) -> Result<Self, Error> {
        let size = (developed.width, developed.height);
        let pixels = Pixels::of(Raster::read(picture)?, picture)?;
        let mut survey = FullSurvey::new(size, developed.full);
        for top in (0..size.1).step_by(ROWS as usize) {
            let strip = Area { left: 0, top, right: size.0, bottom: (top + ROWS).min(size.1) };
            pixels.read(strip)?.into_iter().for_each(|light| survey.add(light.map(part)));
        }
        Ok(Self { pixels, size, turn: turn(developed.orientation), warp, map: survey.map() })
    }

    /// Where the picture shows what the data has at `pixel`.
    fn shown_at(&self, pixel: [f64; 2]) -> [f64; 2] {
        let [x, y] = place(pixel, self.size);
        let upright = self.turn.map(|row| row[0] * x + row[1] * y);
        // The two hardly differ, so going back by as much as there is forward is right after a few times.
        let mut place = upright;
        for _ in 0..3 {
            let there = self.warp.at(place);
            place = [0, 1].map(|axis| place[axis] + upright[axis] - there[axis]);
        }
        place
    }

    /// The pixel of the data that a place of the picture shows.
    fn seen_at(&self, place: [f64; 2]) -> [f64; 2] {
        let [x, y] = self.warp.at(place);
        pixel([0, 1].map(|axis| self.turn[0][axis] * x + self.turn[1][axis] * y), self.size)
    }

    /// The light of some rows, with what was missing where the sensor was full.
    fn rows(&self, top: u32, bottom: u32) -> io::Result<Vec<[f32; 3]>> {
        let read = self.pixels.read(Area { left: 0, top, right: self.size.0, bottom })?;
        let mut light: Vec<_> = read.into_iter().map(|light| light.map(part)).collect();
        for (row, light) in (top..).zip(light.chunks_mut(self.size.0 as usize)) {
            self.map.fill(row as usize, self.size.1 as usize, light);
        }
        Ok(light)
    }

    fn seen(&self, rendering: &Rendering, threads: usize) -> Result<Seen, Error> {
        let table = rendering.table(Lut::SIZE);
        let mut codes = vec![[0; 3]; self.size.0 as usize * self.size.1 as usize];
        let mut shown = vec![[0; 3]; codes.len()];
        let strip = self.size.0 as usize * ROWS as usize;
        let strips: Vec<_> = codes.chunks_mut(strip).zip(shown.chunks_mut(strip)).map(Mutex::new).collect();
        in_tiles(self.size, (self.size.0, ROWS), threads, || {
            |Area { top, bottom, .. }| {
                let light = self.rows(top, bottom)?;
                let mut strip = strips[(top / ROWS) as usize].lock().map_err(|_| io::Error::other("poisoned"))?;
                let (codes, shown) = &mut *strip;
                let mut bytes = Vec::with_capacity(6 * light.len());
                for (index, (code, light)) in codes.iter_mut().zip(light).enumerate() {
                    let index = index as u32;
                    let pixel = [index % self.size.0, top + index / self.size.0].map(f64::from);
                    let rim = rendering.rim(self.shown_at(pixel));
                    *code = light.map(|light| (coded(f64::from(light) * rim) * f64::from(u16::MAX) + 0.5) as u16);
                    bytes.extend(code.iter().flat_map(|code| code.to_ne_bytes()));
                }
                table.apply_16(&mut bytes);
                for (shown, bytes) in shown.iter_mut().zip(bytes.as_chunks::<6>().0) {
                    *shown = [bytes[0], bytes[2], bytes[4]];
                }
                Ok(())
            }
        })?;
        drop(strips);
        Ok(Seen { codes, shown })
    }

    /// Writes the light under each pixel of `picture` to a new file of the same size.
    fn lay_under(
        &self,
        seen: &Seen,
        picture: &Path,
        (target, depth): (&Path, Depth),
        threads: usize,
    ) -> Result<(), Error> {
        let raster = Raster::read(picture)?;
        let size = (raster.width, raster.height);
        let picture = Pixels::of(raster, picture)?;
        let light = Pixels::of(Raster::create(target, size, depth)?, target)?;
        // A smaller picture shows the light of several places in each of its pixels.
        let shrunk = f64::from(self.size.0.max(self.size.1)) / f64::from(size.0.max(size.1));
        let points = (shrunk.round() as u32).max(1);
        let within: Vec<f64> = (0..points).map(|point| (f64::from(point) + 0.5) / f64::from(points) - 0.5).collect();
        let light_at = |column: u32, row: u32, color: [u16; 3]| {
            let color = color.map(|channel| f32::from(channel) / 257.0);
            let mut sum = [0.0; 3];
            for down in &within {
                for right in &within {
                    let there = place([f64::from(column) + right, f64::from(row) + down], size);
                    let code = seen.fitting(self.size, self.seen_at(there), color);
                    sum = [0, 1, 2].map(|channel| sum[channel] + code[channel]);
                }
            }
            let hidden = if depth == Depth::Eight { (noise(column, row) - 0.5) * 257.0 } else { 0.0 };
            sum.map(|sum| (sum / (points * points) as f32 + hidden + 0.5) as u16)
        };
        in_tiles(size, (size.0, ROWS), threads, || {
            |strip: Area| {
                let colors = picture.read(strip)?;
                for (row, colors) in (strip.top..).zip(colors.chunks(size.0 as usize)) {
                    let codes: Vec<_> =
                        (0..).zip(colors).map(|(column, color)| light_at(column, row, *color)).collect();
                    light.write(&light.encoded(&codes), 0, row)?;
                }
                Ok(())
            }
        })?;
        Ok(())
    }

    /// The means of the light and of `picture` in areas all over the photo.
    fn compared(&self, picture: &Path) -> Result<Vec<Sample>, Error> {
        let raster = Raster::read(picture)?;
        let picture = Pixels::of(raster, picture)?;
        let size = (raster.width, raster.height);
        let mut areas = Areas::new(size, AREAS);
        for top in (0..self.size.1).step_by(ROWS as usize) {
            for (index, light) in (0..).zip(self.rows(top, (top + ROWS).min(self.size.1))?) {
                let pixel = [index % self.size.0, top + index / self.size.0].map(f64::from);
                areas.see(self.shown_at(pixel), light);
            }
        }
        for top in (0..size.1).step_by(ROWS as usize) {
            let strip = Area { left: 0, top, right: size.0, bottom: (top + ROWS).min(size.1) };
            picture.read(strip)?.into_iter().for_each(|color| areas.show(color));
        }
        Ok(areas.samples())
    }
}

/// A step of 16 bits as light.
fn part(light: u16) -> f32 {
    f32::from(light) / f32::from(u16::MAX)
}

impl Seen {
    /// The light around a pixel of the data, of which that counts most which is near and fits `color`.
    fn fitting(&self, (width, height): (u32, u32), [x, y]: [f64; 2], color: [f32; 3]) -> [f32; 3] {
        let axis = |at: f64, side: u32| {
            let middle = at.round().clamp(0.0, f64::from(side - 1));
            let off = (at - middle).clamp(-0.5, 0.5) as f32;
            let near = [0.5 * (0.5 - off).powi(2), 0.75 - off * off, 0.5 * (0.5 + off).powi(2)];
            let middle = middle as u32;
            ([middle.saturating_sub(1), middle, (middle + 1).min(side - 1)], near)
        };
        let ((columns, right), (rows, down)) = (axis(x, width), axis(y, height));
        let (mut sum, mut weights) = ([0.0; 3], 0.0);
        for (row, down) in rows.into_iter().zip(down) {
            for (column, right) in columns.into_iter().zip(right) {
                let index = row as usize * width as usize + column as usize;
                let (code, shown) = (self.codes[index], self.shown[index]);
                let off: f32 = shown.into_iter().zip(color).map(|(shown, is)| (f32::from(shown) - is).powi(2)).sum();
                let weight = right * down * (1.0 / (1.0 + (off / (FITTING * FITTING)).powi(2)) + REST);
                sum = [0, 1, 2].map(|channel| sum[channel] + weight * f32::from(code[channel]));
                weights += weight;
            }
        }
        sum.map(|sum| sum / weights)
    }
}

/// What is added to a step of 8 bits before the rest is cut off, 0 to 1. It hides that the steps of light are wide, and
/// goes by the place alone, so that the same photo gives the same file.
fn noise(column: u32, row: u32) -> f32 {
    // Bayer's matrix: each level lies between the steps of the one before.
    let level = |bit: u32| {
        let [right, down] = [column, row].map(|at| (at >> bit) & 1);
        (((right ^ down) << 1) | down) << (2 * (2 - bit))
    };
    ((level(0) + level(1) + level(2)) as f32 + 0.5) / 64.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::tests::stored;

    #[test]
    fn a_place_of_the_picture_is_found_on_the_data_however_that_lies() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let picture = dir.path().join("half.v");
        stored(&picture, (30, 20), Depth::Sixteen, &[1; 30 * 20 * 6]);
        let warp = Warp { radial: [0.95, 0.03, -0.01], shift: [0.01, -0.02] };
        // Where the pixel at 25, 5 comes to lie once the picture is turned as EXIF says.
        let upright = [(25, 5), (4, 5), (4, 14), (25, 14), (5, 25), (14, 25), (14, 4), (5, 4)];
        for (orientation, (column, row)) in (1..).zip(upright) {
            let orientation = Orientation::from_exif(orientation).expect("one of the eight");
            let developed =
                Developed { width: 30, height: 20, orientation, full: [1.0; 3], matrix: [[1.0, 0.0, 0.0]; 3] };
            let sight = Sight::new(&picture, &developed, warp).expect("a picture");
            let size = if orientation.swaps_dimensions() { (20, 30) } else { (30, 20) };
            let there = place([f64::from(column), f64::from(row)], size);
            let shown = sight.shown_at([25.0, 5.0]);
            let is = warp.at(shown);
            assert!((0..2).all(|axis| (is[axis] - there[axis]).abs() < 1e-3), "{orientation:?}: {is:?} {there:?}");
            let back = sight.seen_at(shown);
            assert!((back[0] - 25.0).abs() < 0.02 && (back[1] - 5.0).abs() < 0.02, "{orientation:?}: {back:?}");
        }
    }

    #[test]
    fn light_for_clients_loses_nothing() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let [written, light, read] = ["written.v", "light.png", "read.v"].map(|name| dir.path().join(name));
        let vips = |from: &Path, to: &str| {
            let copied = std::process::Command::new("vips").arg("copy").arg(from).arg(to).status();
            assert!(copied.expect("these tests need vips").success());
        };
        // Every step there is, and half of the way between the last of them.
        let steps = (0..256 * 64_u32).flat_map(|at| {
            let (column, row) = (at % 256, at / 256);
            let near = 236.0 + column as f32 / 16.0;
            [column, 255 - column, (near + noise(column, row)) as u32].map(|code| code as u8)
        });
        let steps: Vec<u8> = steps.collect();
        stored(&written, (256, 64), Depth::Eight, &steps);
        vips(&written, &format!("{}{PREVIEW_OPTIONS}", light.display()));
        vips(&light, &read.display().to_string());
        assert!(std::fs::read(&read).expect("readable")[HEADER as usize..].starts_with(&steps));
    }

    #[test]
    fn noise_has_every_step_once_and_lies_even() {
        let square: Vec<f32> = (0..64).map(|at| noise(at % 8 + 40, at / 8 + 16)).collect();
        let mut steps = square.clone();
        steps.sort_by(f32::total_cmp);
        assert!(steps.iter().enumerate().all(|(step, noise)| (noise * 64.0 - 0.5 - step as f32).abs() < 1e-3));
        for four in 0..16 {
            let at = four / 4 * 16 + four % 4 * 2;
            let mean = (square[at] + square[at + 1] + square[at + 8] + square[at + 9]) / 4.0;
            assert!((mean - 0.5).abs() < 0.13, "{mean}");
        }
    }
}
