//! Drawing the spots of a photo into its picture.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Mutex;

use elea_retouch::{Area, Photo, Rgb, Spot, heal};

use crate::error::Error;
use crate::raster::{Depth, HEADER, Raster};

impl Raster {
    /// Draws spots into the picture, which has three channels. `dir` has room for all that they cover.
    pub fn heal(self, picture: &Path, spots: &[Spot], dir: &Path, threads: usize) -> Result<(), Error> {
        let photo = Pixels {
            raster: self,
            depth: self.colored()?,
            file: File::options().read(true).write(true).open(picture)?,
        };
        // Spots show what the file had where others are drawn, so all of them wait here until nothing reads it any
        // more.
        let drafts = tempfile::tempfile_in(dir)?;
        let laid = Mutex::new((0, Vec::new()));
        heal(&photo, spots, Area::whole(photo.size()), threads, |area, pixels| {
            let bytes = photo.encoded(pixels);
            let start = {
                let (end, areas) =
                    &mut *laid.lock().map_err(|_| io::Error::other("a thread that draws spots panicked"))?;
                let start = *end;
                *end += bytes.len() as u64;
                areas.push((area, start));
                start
            };
            drafts.write_all_at(&bytes, start)
        })?;
        let (_, areas) = laid.into_inner().map_err(|_| io::Error::other("a thread that draws spots panicked"))?;
        for (area, mut start) in areas {
            let mut bytes = vec![0; photo.length(area.width())?];
            for row in area.top..area.bottom {
                drafts.read_exact_at(&mut bytes, start)?;
                photo.file.write_all_at(&bytes, photo.place(area.left, row))?;
                start += bytes.len() as u64;
            }
        }
        Ok(())
    }
}

struct Pixels {
    raster: Raster,
    depth: Depth,
    file: File,
}

impl Pixels {
    /// Where a pixel is in the file.
    fn place(&self, column: u32, row: u32) -> u64 {
        HEADER + u64::from(row) * self.raster.row() + u64::from(column) * self.raster.pixel_size()
    }

    /// The bytes of so many pixels.
    fn length(&self, pixels: u32) -> io::Result<usize> {
        usize::try_from(u64::from(pixels) * self.raster.pixel_size()).map_err(io::Error::other)
    }

    fn encoded(&self, pixels: &[Rgb]) -> Vec<u8> {
        let values = pixels.iter().flatten();
        match self.depth {
            #[expect(clippy::cast_possible_truncation, reason = "at most 255")]
            Depth::Eight => values.map(|value| ((u32::from(*value) + 128) / 257) as u8).collect(),
            Depth::Sixteen => values.flat_map(|value| value.to_ne_bytes()).collect(),
        }
    }
}

impl Photo for Pixels {
    type Error = io::Error;

    fn size(&self) -> (u32, u32) {
        (self.raster.width, self.raster.height)
    }

    fn read(&self, area: Area) -> io::Result<Vec<Rgb>> {
        let mut pixels = Vec::with_capacity(area.width() as usize * area.height() as usize);
        let mut bytes = vec![0; self.length(area.width())?];
        for row in area.top..area.bottom {
            self.file.read_exact_at(&mut bytes, self.place(area.left, row))?;
            match self.depth {
                Depth::Eight => pixels
                    .extend(bytes.as_chunks::<3>().0.iter().map(|pixel| pixel.map(|value| u16::from(value) * 257))),
                Depth::Sixteen => pixels.extend(
                    bytes
                        .as_chunks::<6>()
                        .0
                        .iter()
                        .map(|[a, b, c, d, e, f]| [[*a, *b], [*c, *d], [*e, *f]].map(u16::from_ne_bytes)),
                ),
            }
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::RetouchSpot;
    use elea_retouch::Piece;
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        scene: Scene,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Scene {
        field: usize,
        width: usize,
        height: usize,
        areas: Vec<Field>,
    }

    #[derive(Deserialize)]
    struct Field {
        left: usize,
        top: usize,
        width: usize,
        height: usize,
        colors: [[u8; 3]; 2],
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        retouch: Vec<RetouchSpot>,
        pixels: Vec<([usize; 2], [u8; 3])>,
    }

    impl Scene {
        fn color(&self, column: usize, row: usize) -> [u8; 3] {
            let has = |area: &&Field| {
                (area.left..area.left + area.width).contains(&column)
                    && (area.top..area.top + area.height).contains(&row)
            };
            let area = self.areas.iter().rfind(has).expect("one that is everywhere");
            area.colors[(column / self.field + row / self.field) % 2]
        }

        fn bytes(&self) -> Vec<u8> {
            (0..self.height).flat_map(|row| (0..self.width).flat_map(move |column| self.color(column, row))).collect()
        }
    }

    /// A picture of three channels, with metadata after its pixels.
    fn stored(picture: &Path, (width, height): (u32, u32), depth: Depth, bytes: &[u8]) -> Raster {
        let mut file = 0xb6a6_f208_u32.to_be_bytes().to_vec();
        let format = if depth == Depth::Eight { 0 } else { 2 };
        file.extend([width, height, 3, 0, format, 0, 22].iter().flat_map(|number| number.to_ne_bytes()));
        file.resize(64, 0);
        file.extend(bytes);
        file.extend(b"<root/>");
        std::fs::write(picture, file).expect("writable");
        Raster::read(picture).expect("a picture")
    }

    fn kept(picture: &Path) -> Vec<u8> {
        let file = std::fs::read(picture).expect("readable");
        file[64..].strip_suffix(b"<root/>").expect("its metadata").to_vec()
    }

    fn spots(retouch: &[RetouchSpot]) -> Vec<Spot> {
        retouch.iter().map(Spot::from).collect()
    }

    #[test]
    fn spots_are_drawn_as_the_shared_cases_say_in_both_depths() {
        let cases: Cases = serde_json::from_str(include_str!("../../retouch/cases.json")).expect("cases");
        let dir = tempfile::tempdir().expect("a temporary directory");
        let picture = dir.path().join("picture.v");
        let size =
            (u32::try_from(cases.scene.width).expect("small"), u32::try_from(cases.scene.height).expect("small"));
        let eight = cases.scene.bytes();
        let sixteen: Vec<u8> = eight.iter().flat_map(|byte| (u16::from(*byte) * 257).to_ne_bytes()).collect();
        for case in &cases.cases {
            for (depth, bytes) in [(Depth::Eight, &eight), (Depth::Sixteen, &sixteen)] {
                let raster = stored(&picture, size, depth, bytes);
                raster.heal(&picture, &spots(&case.retouch), dir.path(), 3).expect("drawn");
                let drawn: Vec<u8> = match depth {
                    Depth::Eight => kept(&picture),
                    Depth::Sixteen => {
                        let kept = kept(&picture);
                        let values = kept.as_chunks::<2>().0.iter().map(|value| u16::from_ne_bytes(*value));
                        values.map(|value| u8::try_from((u32::from(value) + 128) / 257).expect("a byte")).collect()
                    }
                };
                for ([column, row], expected) in &case.pixels {
                    let start = (row * cases.scene.width + column) * 3;
                    let pixel = &drawn[start..start + 3];
                    let near = pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= 1);
                    assert!(near, "{}, {depth:?}: {pixel:?}, not {expected:?} at {column}, {row}", case.name);
                }
            }
        }
        assert_eq!(std::fs::read_dir(dir.path()).expect("readable").count(), 1, "nothing is left behind");
    }

    #[test]
    fn a_picture_that_is_cut_off_or_has_no_colour_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let picture = dir.path().join("picture.v");
        let spot =
            Spot { radius: 0.05, copies: false, pieces: vec![Piece { points: vec![[0.5, 0.5]], from: [0.2, 0.0] }] };
        let raster = stored(&picture, (100, 100), Depth::Eight, &vec![90; 30_000]);
        File::options().write(true).open(&picture).expect("there").set_len(15_000).expect("shorter");
        assert!(raster.heal(&picture, &[spot], dir.path(), 2).is_err());
        assert!(Raster { channels: 1, ..raster }.heal(&picture, &[], dir.path(), 1).is_err());
    }
}
