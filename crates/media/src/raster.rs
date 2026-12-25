//! Pictures in vips' own format, uncompressed: a header of 64 bytes, the pixels row by row, and metadata as XML.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::Path;

use base64ct::{Base64, Encoding};
use elea_color::{DetailMap, DetailSurvey, LightMap, Needs, Space, Survey};

use crate::error::{Error, Tool};

const HEADER: u64 = 64;
/// The first bytes of a header, whose numbers are as the machine that writes them has them.
const MAGIC: [[u8; 4]; 2] = [[0x08, 0xf2, 0xa6, 0xb6], [0xb6, 0xa6, 0xf2, 0x08]];
/// Far more than the metadata of a photo; what is beyond is not read.
const MAX_METADATA: u64 = 64 * 1024 * 1024;
/// How much of a picture each thread holds in memory. A multiple of both sizes a pixel can have.
const CHUNK: usize = 6 * 256 * 1024;

/// How the channels of a pixel are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Eight,
    Sixteen,
}

/// What the numbers of a picture mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Grey,
    Rgb,
    Cmyk,
    Other,
}

/// What a header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    /// `None` for a format that no photo is decoded to.
    pub depth: Option<Depth>,
    pub kind: Kind,
}

impl Raster {
    pub fn read(picture: &Path) -> Result<Self, Error> {
        let mut header = [0; 32];
        File::open(picture)?.read_exact_at(&mut header, 0)?;
        let ([magic, words @ ..], _) = header.as_chunks::<4>() else { unreachable!("32 bytes are 8 words") };
        if !MAGIC.contains(magic) {
            return Err(unexpected("not a picture in vips' format"));
        }
        let number = |index: usize| u32::from_ne_bytes(words[index]);
        Ok(Self {
            width: number(0),
            height: number(1),
            channels: number(2),
            // From here on the numbers are those of vips' enumerations. The fourth is no longer used.
            depth: match (number(4), number(5)) {
                (0, 0) => Some(Depth::Eight),
                (2, 0) => Some(Depth::Sixteen),
                _ => None,
            },
            kind: match number(6) {
                1 | 26 => Kind::Grey,
                15 => Kind::Cmyk,
                17 | 22 | 25 => Kind::Rgb,
                _ => Kind::Other,
            },
        })
    }

    fn pixel_size(self) -> u64 {
        let channel = if self.depth == Some(Depth::Sixteen) { 2 } else { 1 };
        u64::from(self.channels) * channel
    }

    fn row(self) -> u64 {
        u64::from(self.width) * self.pixel_size()
    }

    /// The colour profile of the picture, if it has one.
    pub fn profile(self, picture: &Path) -> Result<Option<Profile>, Error> {
        let file = File::open(picture)?;
        let start = HEADER + self.row() * u64::from(self.height);
        let length = file.metadata()?.len().saturating_sub(start).min(MAX_METADATA);
        let mut metadata = vec![0; usize::try_from(length).map_err(io::Error::other)?];
        file.read_exact_at(&mut metadata, start)?;
        let text = String::from_utf8_lossy(&metadata);
        let Some((_, rest)) = text.split_once("name=\"icc-profile-data\">") else { return Ok(None) };
        let encoded = rest.split('<').next().unwrap_or_default();
        let icc = Base64::decode_vec(encoded).map_err(|_| unexpected("an unreadable colour profile"))?;
        Ok(Some(match description(&icc).as_deref().map(str::trim) {
            Some("sRGB" | "sRGB IEC61966-2.1" | "sRGB IEC61966-2-1" | "sRGB built-in") => Profile::Known(Space::Srgb),
            // The second is what vips calls its own.
            Some("Display P3" | "sP3C") => Profile::Known(Space::DisplayP3),
            _ => Profile::Other,
        }))
    }

    /// How the pixels are stored of a picture that has red, green and blue and nothing else.
    fn colored(self) -> Result<Depth, Error> {
        self.depth.filter(|_| self.channels == 3).ok_or_else(|| unexpected("not a picture in colour"))
    }

    /// What the picture has where, as far as that is needed. It has three channels.
    pub fn survey(
        self,
        picture: &Path,
        space: Space,
        needs: Needs,
    ) -> Result<(Option<LightMap>, Option<DetailMap>), Error> {
        let depth = self.colored()?;
        let mut pixels = File::open(picture)?;
        pixels.seek(SeekFrom::Start(HEADER))?;
        let full = (self.width, self.height);
        let mut light = needs.light.then(|| Survey::new(full, space));
        let mut detail = needs.detail.then(|| DetailSurvey::new(full, space));
        let mut buffer = vec![0; CHUNK];
        let mut left = self.row() * u64::from(self.height);
        while left > 0 {
            let part = &mut buffer[..usize::try_from(left.min(CHUNK as u64)).map_err(io::Error::other)?];
            pixels.read_exact(part)?;
            if let Some(survey) = &mut light {
                match depth {
                    Depth::Eight => survey.add_8(part),
                    Depth::Sixteen => survey.add_16(part),
                }
            }
            if let Some(survey) = &mut detail {
                match depth {
                    Depth::Eight => survey.add_8(part),
                    Depth::Sixteen => survey.add_16(part),
                }
            }
            left -= part.len() as u64;
        }
        Ok((light.map(Survey::map), detail.map(DetailSurvey::map)))
    }

    /// Has `change` work on all pixels, in place and with `threads` threads. It gets some of them at a time and the
    /// place of the first, counted row by row. The picture has three channels.
    pub fn change(
        self,
        picture: &Path,
        threads: usize,
        change: impl Fn(Depth, &mut [u8], usize) + Sync,
    ) -> Result<(), Error> {
        let depth = self.colored()?;
        let file = File::options().read(true).write(true).open(picture)?;
        let length = self.row() * u64::from(self.height);
        let chunk = CHUNK as u64;
        let chunks = length.div_ceil(chunk);
        let threads = threads.max(1) as u64;
        let work = |thread: u64| -> io::Result<()> {
            let mut buffer = vec![0; CHUNK];
            for index in (thread..chunks).step_by(usize::try_from(threads).map_err(io::Error::other)?) {
                let start = index * chunk;
                let part = &mut buffer[..usize::try_from(chunk.min(length - start)).map_err(io::Error::other)?];
                file.read_exact_at(part, HEADER + start)?;
                change(depth, part, usize::try_from(start / self.pixel_size()).map_err(io::Error::other)?);
                file.write_all_at(part, HEADER + start)?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let running: Vec<_> = (0..threads).map(|thread| scope.spawn(move || work(thread))).collect();
            running.into_iter().try_for_each(|thread| {
                thread.join().unwrap_or_else(|_| Err(io::Error::other("a thread that changes colours panicked")))
            })
        })?;
        Ok(())
    }
}

/// The colour profile of a picture: one of the spaces the settings are defined in, or another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Known(Space),
    Other,
}

/// The English name in an ICC profile.
fn description(icc: &[u8]) -> Option<String> {
    let word = |at: usize| Some(u32::from_be_bytes(icc.get(at..at.checked_add(4)?)?.try_into().ok()?));
    let place = |at: usize| usize::try_from(word(at)?).ok();
    let count = place(128)?.min(200);
    let tag = (0..count).map(|index| 132 + 12 * index).find(|at| icc.get(*at..at + 4) == Some(b"desc"))?;
    let text = icc.get(place(tag + 4)?..)?;
    let word = |at: usize| usize::try_from(u32::from_be_bytes(text.get(at..at + 4)?.try_into().ok()?)).ok();
    match text.get(..4)? {
        b"desc" => {
            let name = text.get(12..12_usize.checked_add(word(8)?)?)?;
            Some(String::from_utf8_lossy(name).trim_end_matches('\0').to_owned())
        }
        b"mluc" => {
            let (length, start) = (word(20)?, word(24)?);
            let units = text.get(start..start.checked_add(length)?)?.as_chunks::<2>().0;
            Some(String::from_utf16_lossy(&units.iter().map(|unit| u16::from_be_bytes(*unit)).collect::<Vec<_>>()))
        }
        _ => None,
    }
}

fn unexpected(message: &str) -> Error {
    Error::Output { tool: Tool::Vips, message: message.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile with nothing but a `desc` tag that holds `text`.
    fn profile(text: &[u8]) -> Vec<u8> {
        let mut icc = vec![0; 128];
        icc.extend(1_u32.to_be_bytes());
        icc.extend(b"desc");
        icc.extend(144_u32.to_be_bytes());
        icc.extend(u32::try_from(text.len()).expect("short").to_be_bytes());
        icc.extend(text);
        icc
    }

    #[test]
    fn a_profile_tells_its_name_in_both_versions() {
        let mut second = b"desc\0\0\0\0".to_vec();
        second.extend(5_u32.to_be_bytes());
        second.extend(b"sRGB\0");
        assert_eq!(description(&profile(&second)).as_deref(), Some("sRGB"));

        let mut fourth = b"mluc\0\0\0\0".to_vec();
        for number in [1_u32, 12] {
            fourth.extend(number.to_be_bytes());
        }
        fourth.extend(b"enUS");
        let name: Vec<u8> = "Display P3".encode_utf16().flat_map(u16::to_be_bytes).collect();
        fourth.extend(u32::try_from(name.len()).expect("short").to_be_bytes());
        fourth.extend(28_u32.to_be_bytes());
        fourth.extend(name);
        assert_eq!(description(&profile(&fourth)).as_deref(), Some("Display P3"));
    }

    #[test]
    fn a_broken_profile_has_no_name() {
        let far = [b"desc\0\0\0\0".as_slice(), &u32::MAX.to_be_bytes()].concat();
        let odd = [b"mluc".as_slice(), &[0xff; 24]].concat();
        for icc in [Vec::new(), vec![0xff; 400], profile(b""), profile(b"text"), profile(&far), profile(&odd)] {
            assert_eq!(description(&icc), None);
        }
    }
}
