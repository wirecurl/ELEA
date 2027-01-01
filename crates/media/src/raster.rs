//! Pictures in vips' own format, uncompressed: a header of 64 bytes, the pixels row by row, and metadata as XML.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Arc;

use base64ct::{Base64, Encoding};
use elea_color::{
    BrightnessMap, BrightnessSurvey, DetailMap, DetailSurvey, LightMap, Maps, Needs, Space, Subject, SubjectMap,
    SubjectSurvey, Survey, TintMap, TintSurvey, ToneSurvey, Tones, WhiteSurvey,
};

use crate::error::{Error, Tool};

pub(crate) const HEADER: u64 = 64;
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
        let file = File::open(picture)?;
        file.read_exact_at(&mut header, 0)?;
        let ([magic, words @ ..], _) = header.as_chunks::<4>() else { unreachable!("32 bytes are 8 words") };
        if !MAGIC.contains(magic) {
            return Err(unexpected("not a picture in vips' format"));
        }
        let number = |index: usize| u32::from_ne_bytes(words[index]);
        let raster = Self {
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
        };
        // What is worked out with the sizes from here on neither overflows nor leaves the file.
        let length = [raster.width, raster.height, raster.channels]
            .into_iter()
            .try_fold(raster.channel_size(), |length, side| length.checked_mul(u64::from(side)))
            .and_then(|length| length.checked_add(HEADER));
        if length.is_none_or(|length| length == HEADER || length > file.metadata().map_or(0, |file| file.len())) {
            return Err(unexpected("a picture that is not as large as it says"));
        }
        Ok(raster)
    }

    /// A new file for a picture with three channels and no metadata, whose pixels are yet to come.
    pub fn create(target: &Path, (width, height): (u32, u32), depth: Depth) -> Result<Self, Error> {
        // As vips has them: how the pixels are stored, and that they are colours.
        let format = if depth == Depth::Sixteen { 2 } else { 0 };
        let mut header = MAGIC[usize::from(cfg!(target_endian = "little"))].to_vec();
        header.extend([width, height, 3, 0, format, 0, 22].iter().flat_map(|number: &u32| number.to_ne_bytes()));
        header.resize(64, 0);
        let row = u64::from(width) * if depth == Depth::Sixteen { 6 } else { 3 };
        let mut file = File::create_new(target)?;
        file.write_all(&header)?;
        file.seek(SeekFrom::Start(HEADER + row * u64::from(height)))?;
        file.write_all(b"<root/>")?;
        Self::read(target)
    }

    pub fn has_transparency(self) -> bool {
        matches!((self.kind, self.channels), (Kind::Grey, 2) | (Kind::Rgb, 4))
    }

    /// In bytes, or less for a format that no photo is decoded to.
    fn channel_size(self) -> u64 {
        if self.depth == Some(Depth::Sixteen) { 2 } else { 1 }
    }

    pub fn pixel_size(self) -> u64 {
        u64::from(self.channels) * self.channel_size()
    }

    pub fn row(self) -> u64 {
        u64::from(self.width) * self.pixel_size()
    }

    /// A new file in the same format and with the same metadata for a picture of `size` pixels, which are yet to come.
    pub fn begin(self, picture: &Path, size: (u32, u32), target: &Path) -> io::Result<File> {
        let mut file = File::open(picture)?;
        let mut header = [0; 64];
        file.read_exact_at(&mut header, 0)?;
        header[4..8].copy_from_slice(&size.0.to_ne_bytes());
        header[8..12].copy_from_slice(&size.1.to_ne_bytes());
        let mut out = File::create_new(target)?;
        out.write_all_at(&header, 0)?;
        out.seek(SeekFrom::Start(HEADER + u64::from(size.0) * self.pixel_size() * u64::from(size.1)))?;
        file.seek(SeekFrom::Start(HEADER + self.row() * u64::from(self.height)))?;
        io::copy(&mut file.take(MAX_METADATA), &mut out)?;
        Ok(out)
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
    pub fn colored(self) -> Result<Depth, Error> {
        self.depth.filter(|_| self.channels == 3).ok_or_else(|| unexpected("not a picture in colour"))
    }

    /// What the picture has where, as far as that is needed. It has three channels. `subjects` is where those
    /// of its masks were found in it, by the names of their maps.
    pub fn survey(
        self,
        picture: &Path,
        space: Space,
        needs: Needs,
        subjects: &HashMap<String, Subject>,
    ) -> Result<Surveyed, Error> {
        let depth = self.colored()?;
        let full = (self.width, self.height);
        let mut light = needs.light.then(|| Survey::new(full, space));
        let mut detail = needs.detail.then(|| DetailSurvey::new(full, space));
        let mut brightness = needs.brightness.then(|| BrightnessSurvey::new(full, space));
        let mut tints = needs.tints.then(|| TintSurvey::new(full, space));
        let mut edges = (needs.subject && !subjects.is_empty()).then(|| SubjectSurvey::new(full));
        self.go_through(picture, |part| {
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
            if let Some(survey) = &mut brightness {
                match depth {
                    Depth::Eight => survey.add_8(part),
                    Depth::Sixteen => survey.add_16(part),
                }
            }
            if let Some(survey) = &mut tints {
                match depth {
                    Depth::Eight => survey.add_8(part),
                    Depth::Sixteen => survey.add_16(part),
                }
            }
            if let Some(survey) = &mut edges {
                match depth {
                    Depth::Eight => survey.add_8(part),
                    Depth::Sixteen => survey.add_16(part),
                }
            }
        })?;
        let edges = edges.map(SubjectSurvey::edges);
        let map = |(name, subject): (&String, &Subject)| Some((name.clone(), Arc::new(edges.as_ref()?.map(subject))));
        Ok(Surveyed {
            light: light.map(Survey::map),
            detail: detail.map(DetailSurvey::map),
            brightness: brightness.map(BrightnessSurvey::map),
            tints: tints.map(TintSurvey::map),
            subjects: subjects.iter().filter_map(map).collect(),
        })
    }

    /// How bright how much of the picture is. It has three channels, with the numbers of sRGB.
    pub fn tones(self, picture: &Path) -> Result<Tones, Error> {
        let depth = self.colored()?;
        let mut survey = ToneSurvey::new((self.width, self.height), Space::Srgb);
        self.go_through(picture, |part| match depth {
            Depth::Eight => survey.add_8(part),
            Depth::Sixteen => survey.add_16(part),
        })?;
        Ok(survey.tones())
    }

    /// How much brighter a developed RAW is to be shown. It has three channels of 16 bits, with the numbers of sRGB.
    pub fn gain(self, picture: &Path) -> Result<f64, Error> {
        let mut survey = WhiteSurvey::default();
        self.go_through(picture, |part| survey.add_16(part))?;
        Ok(survey.gain())
    }

    /// Hands out all pixels, row by row in pieces that hold whole ones.
    fn go_through(self, picture: &Path, mut look: impl FnMut(&[u8])) -> Result<(), Error> {
        let mut pixels = File::open(picture)?;
        pixels.seek(SeekFrom::Start(HEADER))?;
        let mut buffer = vec![0; CHUNK];
        let mut left = self.row() * u64::from(self.height);
        while left > 0 {
            let part = &mut buffer[..usize::try_from(left.min(CHUNK as u64)).map_err(io::Error::other)?];
            pixels.read_exact(part)?;
            look(part);
            left -= part.len() as u64;
        }
        Ok(())
    }

    /// Has `change` work on all pixels, in place and with `threads` threads. It gets some of them at a time and the
    /// place of the first, counted row by row. The picture has three channels.
    pub fn change(
        self,
        picture: &Path,
        threads: usize,
        change: impl Fn(Depth, &mut [u8], usize) -> io::Result<()> + Sync,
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
                change(depth, part, usize::try_from(start / self.pixel_size()).map_err(io::Error::other)?)?;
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

/// The maps of a picture that its settings need.
#[derive(Debug)]
pub struct Surveyed {
    light: Option<LightMap>,
    detail: Option<DetailMap>,
    brightness: Option<BrightnessMap>,
    tints: Option<TintMap>,
    subjects: HashMap<String, Arc<SubjectMap>>,
}

impl Surveyed {
    pub fn maps(&self) -> Maps<'_> {
        Maps {
            light: self.light.as_ref(),
            detail: self.detail.as_ref(),
            brightness: self.brightness.as_ref(),
            tints: self.tints.as_ref(),
        }
    }

    pub fn subjects(&self) -> &HashMap<String, Arc<SubjectMap>> {
        &self.subjects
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

pub(crate) fn unexpected(message: &str) -> Error {
    Error::Output { tool: Tool::Vips, message: message.into() }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A picture of three channels, with metadata after its pixels.
    pub fn stored(picture: &Path, (width, height): (u32, u32), depth: Depth, bytes: &[u8]) -> Raster {
        let mut file = 0xb6a6_f208_u32.to_be_bytes().to_vec();
        let format = if depth == Depth::Eight { 0 } else { 2 };
        file.extend([width, height, 3, 0, format, 0, 22].iter().flat_map(|number| number.to_ne_bytes()));
        file.resize(64, 0);
        file.extend(bytes);
        file.extend(b"<root/>");
        std::fs::write(picture, file).expect("writable");
        Raster::read(picture).expect("a picture")
    }

    pub fn kept(picture: &Path) -> Vec<u8> {
        let file = std::fs::read(picture).expect("readable");
        file[64..].strip_suffix(b"<root/>").expect("its metadata").to_vec()
    }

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
    fn a_header_that_promises_more_than_there_is_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let picture = dir.path().join("picture.v");
        let read = |width: u32, height: u32, channels: u32, pixels: usize| {
            let mut bytes = MAGIC[0].to_vec();
            bytes.extend([width, height, channels, 0, 0, 0, 22].iter().flat_map(|number| number.to_ne_bytes()));
            bytes.resize(64 + pixels, 0);
            std::fs::write(&picture, bytes).expect("writable");
            Raster::read(&picture)
        };
        assert!(read(4, 5, 3, 60).is_ok());
        assert!(read(4, 5, 3, 59).is_err());
        assert!(read(u32::MAX, u32::MAX, u32::MAX, 60).is_err());
        assert!(read(0, 5, 3, 60).is_err() && read(4, 0, 3, 60).is_err() && read(4, 5, 0, 60).is_err());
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
