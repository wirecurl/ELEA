//! Drawing the spots of a photo into its picture.

use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Mutex;

use elea_retouch::{Area, Eye, Photo, Spot, darken, heal};

use crate::error::Error;
use crate::pixels::Pixels;
use crate::raster::Raster;

impl Raster {
    /// Draws spots into the picture, which has three channels. `dir` has room for all that they cover.
    pub fn heal(self, picture: &Path, spots: &[Spot], dir: &Path, threads: usize) -> Result<(), Error> {
        let photo = Pixels::of(self, picture)?;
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
                photo.write(&bytes, area.left, row)?;
                start += bytes.len() as u64;
            }
        }
        Ok(())
    }
}

impl Raster {
    /// Darkens red eyes in the picture, which has three channels.
    pub fn darken(self, picture: &Path, eyes: &[Eye]) -> Result<(), Error> {
        let photo = Pixels::of(self, picture)?;
        // One after the other, as they may lie on the same pixels.
        for eye in eyes {
            let area = eye.area(photo.size());
            if area.is_empty() {
                continue;
            }
            let mut pixels = photo.read(area)?;
            darken(std::slice::from_ref(eye), photo.size(), area, &mut pixels);
            let bytes = photo.encoded(&pixels);
            for (row, bytes) in (area.top..area.bottom).zip(bytes.chunks_exact(photo.length(area.width())?)) {
                photo.write(bytes, area.left, row)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::{RedEye, RetouchSpot};
    use elea_retouch::Piece;
    use serde::Deserialize;

    use super::*;
    use crate::raster::Depth;
    use crate::raster::tests::{kept, stored};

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
        #[serde(default)]
        eyes: Vec<RedEye>,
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

    fn spots(retouch: &[RetouchSpot]) -> Vec<Spot> {
        retouch.iter().map(Spot::from).collect()
    }

    #[test]
    fn spots_and_eyes_are_drawn_as_the_shared_cases_say_in_both_depths() {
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
                raster.darken(&picture, &case.eyes.iter().map(Eye::from).collect::<Vec<_>>()).expect("drawn");
                let drawn: Vec<u8> = match depth {
                    Depth::Eight => kept(&picture),
                    Depth::Sixteen => {
                        let kept = kept(&picture);
                        let values = kept.as_chunks::<2>().0.iter().map(|value| u16::from_ne_bytes(*value));
                        values.map(|value| u8::try_from((u32::from(value) + 128) / 257).expect("a byte")).collect()
                    }
                };
                // Eight bits round what a spot shows before an eye there is darkened, which makes twice as much of it.
                let is_rounded_twice = depth == Depth::Eight && !case.retouch.is_empty() && !case.eyes.is_empty();
                let most = if is_rounded_twice { 2 } else { 1 };
                for ([column, row], expected) in &case.pixels {
                    let start = (row * cases.scene.width + column) * 3;
                    let pixel = &drawn[start..start + 3];
                    let near = pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= most);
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
        std::fs::File::options().write(true).open(&picture).expect("there").set_len(15_000).expect("shorter");
        assert!(raster.heal(&picture, &[spot], dir.path(), 2).is_err());
        let eye = Eye { at: [0.5, 0.9], radius: 0.05, least: 2.0 };
        assert!(raster.darken(&picture, &[eye]).is_err());
        assert!(Raster { channels: 1, ..raster }.darken(&picture, &[]).is_err());
        assert!(Raster { channels: 1, ..raster }.heal(&picture, &[], dir.path(), 1).is_err());
    }
}
