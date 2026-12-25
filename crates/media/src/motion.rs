//! The video inside a motion photo: Google's Motion Photo and `MicroVideo` formats and Samsung's trailer.
//!
//! The metadata and trailers only say where to look. A clip counts once an MP4 was found there, complete and within
//! the file.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::Media;
use crate::error::Error;
use crate::files::regular_file;
use crate::metadata::Tags;

/// Tags exiftool reports for files that hold a clip or claim to.
const CLIP_TAGS: &[&str] = &[
    "MotionPhoto",
    "MicroVideo",
    "MotionPhotoVideo",
    "EmbeddedVideoType",
    "EmbeddedVideoFile",
    "EmbeddedVideoOffsetSize",
];

/// Boxes at the top level of an MP4. Anything else ends the clip: Samsung's trailer follows it directly.
const MP4_BOXES: &[&[u8; 4]] = &[
    b"ftyp", b"moov", b"mdat", b"moof", b"mfra", b"free", b"skip", b"wide", b"sidx", b"styp", b"emsg", b"meta",
    b"udta", b"uuid", b"pdin", b"prft",
];

/// Bounds the reads a crafted file can cause.
const MAX_BOXES: usize = 4096;
const MAX_FTYP: u64 = 1024;
const MAX_TRAILER_DIRECTORY: u32 = 0x1_0000;
/// Cameras write a dozen or so.
const MAX_TRAILER_ENTRIES: u32 = 512;
/// The type of the trailer's block with the clip, 0x0a30, as entries write it.
const MOTION_PHOTO_DATA: [u8; 4] = [0, 0, 0x30, 0x0a];

/// Where the video lies inside a motion photo's file, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    pub offset: u64,
    pub length: u64,
}

impl Media {
    /// Finds the video inside the photo at `path`. `metadata` is what exiftool reported for it; the file is opened
    /// only when that speaks of a video.
    pub async fn find_clip(&self, path: &Path, metadata: &Map<String, Value>) -> Result<Option<Clip>, Error> {
        if !speaks_of_clip(metadata) {
            return Ok(None);
        }
        let path = regular_file(path).await?;
        let distances = distances_from_end(metadata);
        let found = tokio::task::spawn_blocking(move || Photo::new(File::open(path)?)?.clip(&distances));
        Ok(found.await.map_err(io::Error::other)??)
    }
}

/// Whether the MP4 at `path`, or the `clip` in that file, has its index behind the media data.
pub(crate) async fn index_last(path: PathBuf, clip: Option<Clip>) -> io::Result<bool> {
    let find = move || {
        let mut file = Photo::new(File::open(path)?)?;
        let (start, end) = clip.map_or((0, file.size), |clip| (clip.offset, clip.offset + clip.length));
        file.index_last(start, end)
    };
    tokio::task::spawn_blocking(find).await.map_err(io::Error::other)?
}

/// Which of these blocks the trailer of Samsung's camera has at the end of the photo at `path`. A type is written as its
/// entries write it.
pub(crate) async fn samsung_blocks<const N: usize>(path: PathBuf, types: [[u8; 4]; N]) -> io::Result<[bool; N]> {
    let find = move || {
        let mut photo = Photo::new(File::open(path)?)?;
        let mut found = [false; N];
        for (kind, found) in types.into_iter().zip(&mut found) {
            *found = photo.samsung_block(kind)?.is_some();
        }
        Ok(found)
    };
    tokio::task::spawn_blocking(find).await.map_err(io::Error::other)?
}

/// Whether a photo with this metadata, as exiftool reported it, may hold a video.
#[must_use]
pub fn speaks_of_clip(metadata: &Map<String, Value>) -> bool {
    let tags = Tags::new(metadata);
    let image = tags.string(&["File:MIMEType"]).is_some_and(|mime_type| mime_type.starts_with("image/"));
    // The format reserves 0 for photos that must not play although they may still hold a video.
    let off = tags.number(&["*:MotionPhoto"]).is_some_and(|value| value <= 0.0);
    image && !off && tags.with_tags(CLIP_TAGS).next().is_some()
}

/// How far before the end of the file the XMP says the video begins.
fn distances_from_end(metadata: &Map<String, Value>) -> Vec<u64> {
    let tags = Tags::new(metadata);
    container_distance(&tags).into_iter().chain(tags.integer(&["*:MicroVideoOffset"])).collect()
}

/// The lengths of the container's items from the video on. exiftool leaves out missing lengths, usually the photo's
/// own, so the lists only line up from their ends.
fn container_distance(tags: &Tags) -> Option<u64> {
    let semantics = tags.list("DirectoryItemSemantic");
    let video = semantics.iter().rposition(|semantic| semantic.as_str() == Some("MotionPhoto"))?;
    let lengths = tags.list("DirectoryItemLength");
    let from = lengths.len().checked_sub(semantics.len() - video)?;
    lengths[from..].iter().try_fold(0u64, |sum, length| {
        sum.checked_add(length.as_u64().or_else(|| length.as_str()?.trim().parse().ok())?)
    })
}

/// The four bytes at `at`, which lies within `bytes`.
fn word<const N: usize>(bytes: &[u8; N], at: usize) -> [u8; 4] {
    std::array::from_fn(|index| bytes[at + index])
}

struct Photo<R> {
    file: R,
    size: u64,
}

struct Mp4Box {
    kind: [u8; 4],
    content: u64,
    /// May lie past the end of the file when that was cut short.
    end: u64,
}

impl<R: Read + Seek> Photo<R> {
    fn new(mut file: R) -> io::Result<Self> {
        let size = file.seek(SeekFrom::End(0))?;
        Ok(Self { file, size })
    }

    fn clip(&mut self, distances: &[u64]) -> io::Result<Option<Clip>> {
        if let Some((start, end)) = self.video_box()?
            && let Some(clip) = self.mp4(start, end)?
        {
            return Ok(Some(clip));
        }
        if let Some((start, end)) = self.samsung_block(MOTION_PHOTO_DATA)?
            && let Some((start, end)) = self.samsung_video(start, end)?
            && let Some(clip) = self.mp4(start, end)?
        {
            return Ok(Some(clip));
        }
        for distance in distances {
            if let Some(start) = self.size.checked_sub(*distance)
                && let Some(clip) = self.mp4(start, self.size)?
            {
                return Ok(Some(clip));
            }
        }
        Ok(None)
    }

    fn bytes<const N: usize>(&mut self, at: u64) -> io::Result<Option<[u8; N]>> {
        if at.checked_add(N as u64).is_none_or(|end| end > self.size) {
            return Ok(None);
        }
        let mut bytes = [0; N];
        self.file.seek(SeekFrom::Start(at))?;
        self.file.read_exact(&mut bytes)?;
        Ok(Some(bytes))
    }

    /// The box at `at` in a region that ends at `end`.
    fn mp4_box(&mut self, at: u64, end: u64) -> io::Result<Option<Mp4Box>> {
        let Some(head) = self.bytes::<8>(at)? else { return Ok(None) };
        let (header, size) = match u32::from_be_bytes(word(&head, 0)) {
            0 => (8, end.saturating_sub(at)),
            1 => match self.bytes(at + 8)? {
                Some(size) => (16, u64::from_be_bytes(size)),
                None => return Ok(None),
            },
            size => (8, size.into()),
        };
        let valid = size >= header;
        Ok(valid.then(|| Mp4Box { kind: word(&head, 4), content: at + header, end: at.saturating_add(size) }))
    }

    /// Whether the media data comes before the index in the MP4 from `start` to `end`.
    fn index_last(&mut self, start: u64, end: u64) -> io::Result<bool> {
        let mut at = start;
        for _ in 0..MAX_BOXES {
            let next = if at < end { self.mp4_box(at, end)? } else { None };
            match next {
                Some(next) if next.kind == *b"moov" => return Ok(false),
                Some(next) if next.kind == *b"mdat" => return Ok(true),
                Some(next) => at = next.end,
                None => return Ok(false),
            }
        }
        Ok(false)
    }

    /// The MP4 that begins at `start` and lies before `end`, without what follows it there.
    fn mp4(&mut self, start: u64, end: u64) -> io::Result<Option<Clip>> {
        if start == 0 || end > self.size {
            return Ok(None);
        }
        let (mut index, mut media) = (false, false);
        let mut at = start;
        for _ in 0..MAX_BOXES {
            let next = if at < end { self.mp4_box(at, end)? } else { None };
            let next = next.filter(|next| MP4_BOXES.contains(&&next.kind) && (at == start) == (next.kind == *b"ftyp"));
            let Some(next) = next else {
                return Ok((index && media).then_some(Clip { offset: start, length: at - start }));
            };
            if next.end > end || (at == start && next.end - at > MAX_FTYP) {
                return Ok(None);
            }
            index |= next.kind == *b"moov";
            media |= matches!(&next.kind, b"mdat" | b"moof");
            at = next.end;
        }
        Ok(None)
    }

    /// The content of the box a HEIC or AVIF motion photo keeps its video in.
    fn video_box(&mut self) -> io::Result<Option<(u64, u64)>> {
        let mut at = 0;
        for _ in 0..MAX_BOXES {
            let Some(next) = self.mp4_box(at, self.size)? else { break };
            match &next.kind {
                b"mpvd" => return Ok(Some((next.content, next.end))),
                b"ftyp" => {}
                _ if at == 0 => break,
                _ => {}
            }
            at = next.end;
        }
        Ok(None)
    }

    /// The first block of this type in Samsung's trailer, whose directory ends the file: `SEFH`, a version and the number
    /// of entries of 12 bytes, then its length and `SEFT`. An entry has the type of its block, how far before the
    /// directory it starts and its size. The block repeats the type.
    fn samsung_block(&mut self, kind: [u8; 4]) -> io::Result<Option<(u64, u64)>> {
        let mut end = self.size;
        // Sound recorded with the photo adds a block of its own behind the directory: its length, `QDIO` and `BS`.
        if let Some(tail) = self.tail::<10>(end)?.filter(|tail| tail.ends_with(b"QDIOBS")) {
            let Some(before) = end.checked_sub(u64::from(u32::from_le_bytes(word(&tail, 0))) + 10) else {
                return Ok(None);
            };
            end = before;
        }
        let Some(tail) = self.tail::<8>(end)?.filter(|tail| tail.ends_with(b"SEFT")) else { return Ok(None) };
        let length = u32::from_le_bytes(word(&tail, 0));
        let Some(directory) = end.checked_sub(u64::from(length) + 8).filter(|_| length < MAX_TRAILER_DIRECTORY) else {
            return Ok(None);
        };
        let Some(head) = self.bytes::<12>(directory)?.filter(|head| head.starts_with(b"SEFH")) else { return Ok(None) };
        let entries = u32::from_le_bytes(word(&head, 8)).min(length / 12).min(MAX_TRAILER_ENTRIES);
        for index in 1..=u64::from(entries) {
            let Some(entry) = self.bytes::<12>(directory + index * 12)? else { break };
            if entry[..4] == kind {
                let [back, size] = [4, 8].map(|at| u64::from(u32::from_le_bytes(word(&entry, at))));
                let Some(start) = directory.checked_sub(back).filter(|_| (8..=back).contains(&size)) else {
                    return Ok(None);
                };
                return Ok((self.bytes(start)? == Some(kind)).then_some((start, start + size)));
            }
        }
        Ok(None)
    }

    /// The video of a trailer block: 4 bytes with its type, the length of its name, the name and the data, which in a
    /// HEIC only points to the video box.
    fn samsung_video(&mut self, start: u64, end: u64) -> io::Result<Option<(u64, u64)>> {
        let Some(head) = self.bytes::<8>(start)? else { return Ok(None) };
        let data = start + 8 + u64::from(u32::from_le_bytes(word(&head, 4)));
        if end.checked_sub(data) == Some(12)
            && let Some(pointer) = self.bytes::<12>(data)?.filter(|pointer| pointer.starts_with(b"mpv2"))
        {
            let [offset, length] = [4, 8].map(|at| u64::from(u32::from_be_bytes(word(&pointer, at))));
            return Ok(Some((offset, offset + length)));
        }
        Ok((data < end).then_some((data, end)))
    }

    /// The last bytes before `end`.
    fn tail<const N: usize>(&mut self, end: u64) -> io::Result<Option<[u8; N]>> {
        end.checked_sub(N as u64).map_or(Ok(None), |at| self.bytes(at))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;

    const STILL: &[u8] = b"\xff\xd8 a photo \xff\xd9";

    fn mp4_box(kind: [u8; 4], content: &[u8]) -> Vec<u8> {
        let size = u32::try_from(content.len() + 8).expect("small");
        [size.to_be_bytes().as_slice(), &kind, content].concat()
    }

    fn video() -> Vec<u8> {
        [
            mp4_box(*b"ftyp", b"isom\0\0\x02\0isom"),
            mp4_box(*b"moov", b"index"),
            mp4_box(*b"free", b""),
            mp4_box(*b"mdat", &[7; 100]),
        ]
        .concat()
    }

    /// Samsung's trailer with a clip and a second block.
    fn trailer(video: &[u8]) -> Vec<u8> {
        let block = |kind: [u8; 4], name: &[u8], data: &[u8]| {
            let length = u32::try_from(name.len()).expect("short");
            [kind.as_slice(), &length.to_le_bytes(), name, data].concat()
        };
        let blocks =
            [block(MOTION_PHOTO_DATA, b"MotionPhoto_Data", video), block([0, 0, 1, 0x0a], b"Image_UTC_Data", b"17")];
        let mut directory = [b"SEFH".as_slice(), &107u32.to_le_bytes(), &2u32.to_le_bytes()].concat();
        let mut back = blocks[0].len() + blocks[1].len();
        for block in &blocks {
            directory.extend_from_slice(&block[..4]);
            directory.extend(u32::try_from(back).expect("small").to_le_bytes());
            directory.extend(u32::try_from(block.len()).expect("small").to_le_bytes());
            back -= block.len();
        }
        let length = u32::try_from(directory.len()).expect("small").to_le_bytes();
        [blocks.concat(), directory, length.to_vec(), b"SEFT".to_vec()].concat()
    }

    fn find(photo: &[u8], distances: &[usize]) -> Option<Clip> {
        let distances: Vec<u64> = distances.iter().map(|distance| *distance as u64).collect();
        Photo::new(Cursor::new(photo)).and_then(|mut photo| photo.clip(&distances)).expect("readable")
    }

    fn at(offset: usize, video: &[u8]) -> Clip {
        Clip { offset: offset as u64, length: video.len() as u64 }
    }

    #[test]
    fn an_index_behind_the_media_data_is_seen() {
        let (ftyp, wide) = (mp4_box(*b"ftyp", b"qt  "), mp4_box(*b"wide", b""));
        let (moov, mdat) = (mp4_box(*b"moov", b"index"), mp4_box(*b"mdat", &[7; 100]));
        let last = |parts: &[&[u8]], start: usize| {
            let file = parts.concat();
            let mut file = Photo::new(Cursor::new(file)).expect("a file");
            let end = file.size;
            file.index_last(start as u64, end).expect("readable")
        };
        assert!(last(&[&ftyp, &wide, &mdat, &moov], 0));
        assert!(!last(&[&ftyp, &moov, &wide, &mdat], 0));
        assert!(last(&[STILL, &ftyp, &mdat, &moov], STILL.len()), "in a photo");
        assert!(!last(&[&ftyp], 0), "neither");
        assert!(!last(&[b"no boxes at all"], 0));
    }

    #[test]
    fn a_clip_is_found_where_the_xmp_says() {
        let video = video();
        assert_eq!(find(&[STILL, &video].concat(), &[video.len()]), Some(at(STILL.len(), &video)));
        let padded = [STILL, &[0; 24], &video].concat();
        assert_eq!(find(&padded, &[video.len()]), Some(at(STILL.len() + 24, &video)));
        assert_eq!(
            find(&[STILL, &video].concat(), &[3, video.len()]),
            Some(at(STILL.len(), &video)),
            "the second hint"
        );
    }

    #[test]
    fn a_lying_offset_finds_nothing() {
        let video = video();
        let photo = [STILL, &video].concat();
        for distance in [0, 1, video.len() - 1, video.len() + 1, photo.len(), photo.len() + 1, usize::MAX] {
            assert_eq!(find(&photo, &[distance]), None, "{distance}");
        }
        assert_eq!(find(&video, &[video.len()]), None, "a video is not a photo with a clip");
    }

    #[test]
    fn an_incomplete_clip_does_not_count() {
        let video = video();
        for length in 0..video.len() {
            let photo = [STILL, &video[..length]].concat();
            assert_eq!(find(&photo, &[length]), None, "cut to {length} bytes");
            let sizes_lie = [STILL, &trailer(&video)[..length + 24]].concat();
            assert_eq!(find(&sizes_lie, &[length]), None, "a trailer cut to {length} bytes");
        }
        let no_media = [mp4_box(*b"ftyp", b"isom\0\0\x02\0"), mp4_box(*b"moov", b"index")].concat();
        assert_eq!(find(&[STILL, &no_media].concat(), &[no_media.len()]), None);
    }

    #[test]
    fn box_sizes_may_be_long_or_open() {
        let start = [mp4_box(*b"ftyp", b"isom\0\0\x02\0"), mp4_box(*b"moov", b"index")].concat();
        let long = [&start[..], &1u32.to_be_bytes(), b"mdat", &26u64.to_be_bytes(), &[7; 10]].concat();
        assert_eq!(find(&[STILL, &long].concat(), &[long.len()]), Some(at(STILL.len(), &long)));
        let open = [&start[..], &0u32.to_be_bytes(), b"mdat", &[7; 10]].concat();
        assert_eq!(find(&[STILL, &open].concat(), &[open.len()]), Some(at(STILL.len(), &open)));
        for size in [0, 15, u64::MAX] {
            let lying = [&start[..], &1u32.to_be_bytes(), b"mdat", &size.to_be_bytes(), &[7; 10]].concat();
            assert_eq!(find(&[STILL, &lying].concat(), &[lying.len()]), None, "{size}");
        }
    }

    #[test]
    fn many_boxes_end_the_search() {
        let video = [video(), mp4_box(*b"free", b"").repeat(MAX_BOXES)].concat();
        assert_eq!(find(&[STILL, &video].concat(), &[video.len()]), None);
    }

    #[test]
    fn samsungs_trailer_leads_to_the_clip() {
        let video = video();
        let trailer = trailer(&video);
        let photo = [STILL, &trailer].concat();
        let expected = Some(at(STILL.len() + 24, &video));
        assert_eq!(find(&photo, &[]), expected);
        // The XMP counts from the clip to the end of the file, trailer included.
        let cut = [&photo[..photo.len() - 1], b"X"].concat();
        assert_eq!(find(&cut, &[trailer.len() - 24]), expected, "without what follows the clip");
        let sound = [&photo[..], b"QDIO", &[0; 16], &20u32.to_le_bytes(), b"QDIOBS"].concat();
        assert_eq!(find(&sound, &[]), expected);
    }

    #[test]
    fn a_broken_trailer_finds_nothing() {
        let trailer = trailer(&video());
        let photo = [STILL, &trailer].concat();
        let directory = photo.len() - 8 - 36;
        for (at, value) in [
            (photo.len() - 8, u32::MAX),
            (photo.len() - 8, 0),
            (photo.len() - 8, 0xffff),
            (directory, 0),
            (directory + 8, 0),
            (directory + 16, u32::MAX),
            (directory + 16, 0),
            (directory + 20, u32::MAX),
            (directory + 20, 0),
            (STILL.len(), 0),
            (STILL.len() + 4, u32::MAX),
        ] {
            let mut broken = photo.clone();
            broken[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(find(&broken, &[]), None, "{value:#x} at {at}");
        }
        assert_eq!(find(&trailer[trailer.len() - 8..], &[]), None);
        assert_eq!(find(b"QDIOBS", &[]), None);
        assert_eq!(find(&[&[0xff; 4], b"QDIOBS".as_slice()].concat(), &[]), None);
    }

    #[test]
    fn a_long_directory_is_read_no_further_than_cameras_write() {
        let video = video();
        let mut photo = [STILL, &trailer(&video)].concat();
        let (tail, directory) = (photo.len() - 8, photo.len() - 8 - 36);
        let entry: [u8; 12] = photo[directory + 12..directory + 24].try_into().expect("an entry");
        photo.truncate(tail);
        let with_others = |others: u32| {
            let others = usize::try_from(others).expect("small");
            let entries = [vec![[0u8; 12]; others].concat(), entry.to_vec()].concat();
            let count = u32::try_from(others + 1).expect("small").to_le_bytes();
            let length = u32::try_from(12 + entries.len()).expect("small").to_le_bytes();
            [&photo[..directory + 8], &count, &entries, &length, b"SEFT"].concat()
        };
        assert!(find(&with_others(MAX_TRAILER_ENTRIES - 1), &[]).is_some());
        assert_eq!(find(&with_others(MAX_TRAILER_ENTRIES), &[]), None);
    }

    #[test]
    fn a_heic_keeps_its_clip_in_a_box() {
        let video = video();
        let image =
            [mp4_box(*b"ftyp", b"heic\0\0\0\0"), mp4_box(*b"meta", b"items"), mp4_box(*b"mdat", b"hevc")].concat();
        let offset = image.len() + 8;
        let google = [&image[..], &mp4_box(*b"mpvd", &video)].concat();
        assert_eq!(find(&google, &[]), Some(at(offset, &video)));

        let pointer = |offset: usize, size: usize| {
            let numbers = [offset, size].map(|number| u32::try_from(number).expect("small").to_be_bytes());
            mp4_box(*b"sefd", &trailer(&[b"mpv2", numbers.as_flattened()].concat()))
        };
        let samsung = [&google[..], &pointer(offset, video.len())].concat();
        assert_eq!(find(&samsung, &[]), Some(at(offset, &video)));
        // The trailer alone also leads there.
        let mut unnamed = samsung;
        unnamed[image.len() + 4..offset].copy_from_slice(b"free");
        assert_eq!(find(&unnamed, &[]), Some(at(offset, &video)));
        let lying = [&unnamed[..google.len()], &pointer(offset + 1, video.len())].concat();
        assert_eq!(find(&lying, &[]), None);
        let beyond = [&unnamed[..google.len()], &pointer(offset, video.len() * 9)].concat();
        assert_eq!(find(&beyond, &[]), None);

        assert_eq!(find(&google[..google.len() - 1], &[]), None, "cut short");
        assert_eq!(find(&[&image[..], &mp4_box(*b"mpvd", b"")].concat(), &[]), None);
        assert_eq!(find(&image, &[]), None);
    }

    fn metadata(value: &Value) -> Map<String, Value> {
        value.as_object().cloned().expect("the sample is an object")
    }

    #[test]
    fn metadata_speaks_of_a_clip() {
        let photo = |key: &str, value: Value| metadata(&json!({ "File:MIMEType": "image/jpeg", key: value }));
        assert!(speaks_of_clip(&photo("XMP-GCamera:MotionPhoto", json!(1))));
        assert!(speaks_of_clip(&photo("XMP-GCamera:MicroVideo", json!(1))));
        assert!(speaks_of_clip(&photo("Samsung:EmbeddedVideoType", json!("MotionPhoto_Data"))));
        assert!(speaks_of_clip(&photo("QuickTime:MotionPhotoVideo", json!("(Binary data 9 bytes)"))));
        assert!(!speaks_of_clip(&photo("IFD0:Make", json!("Google"))));
        assert!(!speaks_of_clip(&photo("XMP-GCamera:MotionPhoto", json!(0))));
        let mut off = photo("XMP-GCamera:MotionPhoto", json!("-1"));
        off.insert("Samsung:EmbeddedVideoType".into(), json!("MotionPhoto_Data"));
        assert!(!speaks_of_clip(&off));
        assert!(!speaks_of_clip(&metadata(&json!({ "File:MIMEType": "video/mp4", "XMP-GCamera:MotionPhoto": 1 }))));
    }

    #[test]
    fn distances_come_from_the_container_and_the_micro_video() {
        let container = |semantics: Value, lengths: Value| {
            distances_from_end(&metadata(&json!({
                "XMP-GContainer:DirectoryItemSemantic": semantics,
                "XMP-GContainer:DirectoryItemLength": lengths,
            })))
        };
        let items = json!(["Primary", "GainMap", "MotionPhoto"]);
        assert_eq!(container(items.clone(), json!([0, 40, 900])), [900]);
        assert_eq!(container(items.clone(), json!([40, 900])), [900], "the photo names no length");
        assert_eq!(container(items.clone(), json!(["40", "900"])), [900]);
        assert_eq!(container(json!(["MotionPhoto", "Later"]), json!([900, 5])), [905]);
        assert_eq!(container(json!("MotionPhoto"), json!(900)), [900]);
        assert_eq!(container(items.clone(), json!([])), [] as [u64; 0]);
        assert_eq!(container(items, json!([0, 1, -900])), [] as [u64; 0]);
        assert_eq!(container(json!(["MotionPhoto", "x"]), json!([u64::MAX, 1])), [] as [u64; 0]);
        assert_eq!(container(json!(["Primary", "GainMap"]), json!([0, 40])), [] as [u64; 0]);
        assert_eq!(distances_from_end(&metadata(&json!({ "XMP-GCamera:MicroVideoOffset": 77 }))), [77]);
    }
}
