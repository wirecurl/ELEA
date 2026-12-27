//! Parts of a picture with three channels, read, written and shared among threads.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use elea_retouch::{Area, Photo, Rgb};

use crate::error::Error;
use crate::raster::{Depth, HEADER, Raster};

/// The pixels of a picture in 16 bits, however its file has them.
pub struct Pixels {
    raster: Raster,
    depth: Depth,
    file: File,
}

impl Pixels {
    /// Those of a file that is there already.
    pub fn of(raster: Raster, picture: &Path) -> Result<Self, Error> {
        Ok(Self { raster, depth: raster.colored()?, file: File::options().read(true).write(true).open(picture)? })
    }

    /// Those of a new file in the format of these, which are yet to come.
    pub fn begin(&self, picture: &Path, target: &Path) -> io::Result<Self> {
        Ok(Self { file: self.raster.begin(picture, self.size(), target)?, ..*self })
    }

    /// Where a pixel is in the file.
    fn place(&self, column: u32, row: u32) -> u64 {
        HEADER + u64::from(row) * self.raster.row() + u64::from(column) * self.raster.pixel_size()
    }

    /// The bytes of so many pixels.
    pub fn length(&self, pixels: u32) -> io::Result<usize> {
        usize::try_from(u64::from(pixels) * self.raster.pixel_size()).map_err(io::Error::other)
    }

    pub fn encoded(&self, pixels: &[Rgb]) -> Vec<u8> {
        let values = pixels.iter().flatten();
        match self.depth {
            #[expect(clippy::cast_possible_truncation, reason = "at most 255")]
            Depth::Eight => values.map(|value| ((u32::from(*value) + 128) / 257) as u8).collect(),
            Depth::Sixteen => values.flat_map(|value| value.to_ne_bytes()).collect(),
        }
    }

    /// Puts [encoded](Self::encoded) pixels where the file has those of a row from `column` on.
    pub fn write(&self, bytes: &[u8], column: u32, row: u32) -> io::Result<()> {
        self.file.write_all_at(bytes, self.place(column, row))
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

/// Has `threads` threads work on all of a picture of `size` pixels in tiles of at most `tile`. Each has what `begin`
/// makes for it.
pub fn in_tiles<Work: FnMut(Area) -> io::Result<()>>(
    size: (u32, u32),
    tile: (u32, u32),
    threads: usize,
    begin: impl Fn() -> Work + Sync,
) -> io::Result<()> {
    let across = u64::from(size.0.div_ceil(tile.0));
    let count = across * u64::from(size.1.div_ceil(tile.1));
    let next = AtomicU64::new(0);
    let work = || -> io::Result<()> {
        let mut draw = begin();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                return Ok(());
            }
            let place =
                |index: u64, side: u32| u32::try_from(index).map(|index| index * side).map_err(io::Error::other);
            let (left, top) = (place(index % across, tile.0)?, place(index / across, tile.1)?);
            let (right, bottom) = (left.saturating_add(tile.0).min(size.0), top.saturating_add(tile.1).min(size.1));
            draw(Area { left, top, right, bottom })?;
        }
    };
    std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads.max(1)).map(|_| scope.spawn(work)).collect();
        running.into_iter().try_for_each(|thread| {
            thread.join().unwrap_or_else(|_| Err(io::Error::other("a thread that draws a picture panicked")))
        })
    })
}
