//! Taking noise out of the picture of a photo and sharpening it.

use std::io;
use std::ops::Range;
use std::path::Path;

use elea_detail::Detail;
use elea_retouch::{Area, Photo};

use crate::error::Error;
use crate::pixels::{Pixels, in_tiles};
use crate::raster::Raster;

/// What is drawn at a time. Each thread holds some 45 MB for it; smaller ones would be read and worked out twice for a
/// larger part.
const TILE: (u32, u32) = (1024, 512);

impl Raster {
    /// Draws the picture, which has three channels, with `detail` into `target`, a new file in the same format with the
    /// same metadata.
    pub fn refine(self, picture: &Path, detail: &Detail, target: &Path, threads: usize) -> Result<(), Error> {
        let photo = Pixels::of(self, picture)?;
        let drawn = photo.begin(picture, target)?;
        in_tiles(photo.size(), TILE, threads, || {
            |area| {
                let columns = needed(detail, area.left..area.right, self.width)?;
                let rows = needed(detail, area.top..area.bottom, self.height)?;
                let read = Area { left: columns.start, top: rows.start, right: columns.end, bottom: rows.end };
                let width = read.width() as usize;
                let pixels = detail.draw(&photo.read(read)?, width);
                let lines = pixels.chunks_exact(width).skip((area.top - rows.start) as usize);
                for (row, line) in (area.top..area.bottom).zip(lines) {
                    let line = &line[(area.left - columns.start) as usize..][..area.width() as usize];
                    drawn.write(&drawn.encoded(line), area.left, row)?;
                }
                Ok(())
            }
        })?;
        Ok(())
    }
}

/// What a part of a side needs to be drawn.
fn needed(detail: &Detail, part: Range<u32>, side: u32) -> io::Result<Range<u32>> {
    let needed = detail.needed(part.start as usize..part.end as usize, side as usize);
    let place = |place: usize| u32::try_from(place).map_err(io::Error::other);
    Ok(place(needed.start)?..place(needed.end)?)
}

#[cfg(test)]
mod tests {
    use elea_detail::Amounts;

    use super::*;
    use crate::raster::Depth;
    use crate::raster::tests::{kept, stored};

    const AMOUNTS: Amounts = Amounts { sharpness: 60.0, radius: 1.0, protection: 30.0, noise: 50.0, color_noise: 50.0 };

    #[test]
    fn tiles_make_up_the_whole_in_both_depths() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let (picture, target) = (dir.path().join("picture.v"), dir.path().join("target.v"));
        // Two tiles across and two down, the second of which are narrower than what they need of the first.
        let (width, height) = (1033_u32, 540_u32);
        let level = |index: u32| u8::try_from((index.wrapping_mul(0x9E37_79B1) >> 24) / 6 + 90).expect("a byte");
        let eight: Vec<u8> = (0..width * height * 3).map(level).collect();
        let detail = Detail::new(&AMOUNTS, 1.0).expect("something to do");
        let pixels: Vec<_> =
            eight.as_chunks::<3>().0.iter().map(|pixel| pixel.map(|value| u16::from(value) * 257)).collect();
        let whole = detail.draw(&pixels, width as usize);
        let sixteen = eight.iter().flat_map(|byte| (u16::from(*byte) * 257).to_ne_bytes()).collect();

        for (depth, bytes) in [(Depth::Eight, eight), (Depth::Sixteen, sixteen)] {
            let raster = stored(&picture, (width, height), depth, &bytes);
            raster.refine(&picture, &detail, &target, 3).expect("drawn");
            let expected: Vec<u8> = match depth {
                Depth::Eight => whole
                    .iter()
                    .flatten()
                    .map(|value| u8::try_from((u32::from(*value) + 128) / 257).expect("a byte"))
                    .collect(),
                Depth::Sixteen => whole.iter().flatten().flat_map(|value| value.to_ne_bytes()).collect(),
            };
            assert!(kept(&target) == expected, "{depth:?}");
            assert!(kept(&picture) == bytes, "{depth:?}: the step before stays as it is");
            std::fs::remove_file(&target).expect("removed");
        }
    }

    #[test]
    fn a_picture_that_is_cut_off_or_has_no_colour_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let (picture, target) = (dir.path().join("picture.v"), dir.path().join("target.v"));
        let detail = Detail::new(&AMOUNTS, 1.0).expect("something to do");
        let raster = stored(&picture, (100, 100), Depth::Eight, &vec![90; 30_000]);
        std::fs::File::options().write(true).open(&picture).expect("there").set_len(15_000).expect("shorter");
        assert!(raster.refine(&picture, &detail, &target, 2).is_err());
        assert!(Raster { channels: 1, ..raster }.refine(&picture, &detail, &dir.path().join("grey.v"), 1).is_err());
    }
}
