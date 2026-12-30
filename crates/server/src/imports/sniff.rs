//! What a file is and whether it says when it was taken, told from its bytes while they stream past.

use crate::db::import_entries::EntryKind;

/// How much of a file's beginning is kept to look into. Cameras write their metadata there.
pub const HEAD: usize = 256 * 1024;

const PHOTOS: [&str; 16] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "webp", "heic", "heif", "hif", "avif", "jxl", "bmp", "tif", "tiff",
    "insp",
];
const RAWS: [&str; 18] = [
    "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "srw", "raw", "3fr",
    "erf", "mrw",
];
const VIDEOS: [&str; 19] = [
    "mp4", "mov", "m4v", "3gp", "3g2", "avi", "mkv", "webm", "mpg", "mpeg", "mts", "m2ts", "wmv", "asf", "flv", "mod",
    "tod", "vob", "insv",
];
const ARCHIVES: [&str; 8] = ["zip", "tgz", "gz", "tar", "7z", "rar", "bz2", "xz"];
/// What browsers, icloudpd and others call a file while they load it. Its bytes begin like those of the whole one.
const UNFINISHED: [&str; 4] = ["part", "partial", "crdownload", "filepart"];

/// What the file is, by its first bytes and only where they are unknown by its name.
pub fn kind_of(head: &[u8], name: &str) -> EntryKind {
    if UNFINISHED.contains(&extension(name).as_str()) {
        return EntryKind::Other;
    }
    by_bytes(head).unwrap_or_else(|| by_name(name))
}

fn by_bytes(head: &[u8]) -> Option<EntryKind> {
    use EntryKind::{Photo, Video};
    let at = |start: usize, bytes: &[u8]| head.get(start..).is_some_and(|rest| rest.starts_with(bytes));
    if at(4, b"ftyp") {
        let brand = head.get(8..12)?;
        let still: [&[u8]; 9] = [b"heic", b"heix", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis", b"crx "];
        return match brand {
            b"M4A " | b"M4B " | b"M4P " => Some(EntryKind::Other),
            brand if still.contains(&brand) => Some(Photo),
            _ => Some(Video),
        };
    }
    let photo: [&[u8]; 14] = [
        b"\xff\xd8\xff",
        b"\x89PNG\r\n\x1a\n",
        b"GIF87a",
        b"GIF89a",
        b"II*\0",
        b"MM\0*",
        b"IIRO",
        b"IIRS",
        b"MMOR",
        b"IIU\0",
        b"FUJIFILMCCD-RAW",
        b"\0MRM",
        b"\0\0\0\x0cJXL \r\n\x87\n",
        b"\xff\x0a",
    ];
    if photo.iter().any(|magic| at(0, magic)) || at(0, b"RIFF") && at(8, b"WEBP") {
        return Some(Photo);
    }
    let video: [&[u8]; 5] =
        [b"\x1a\x45\xdf\xa3", b"\0\0\x01\xba", b"\0\0\x01\xb3", b"\x30\x26\xb2\x75\x8e\x66\xcf\x11", b"FLV\x01"];
    let quicktime = [b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"].iter().any(|name| at(4, *name));
    let transport = at(0, b"G") && at(188, b"G") && at(376, b"G") || at(4, b"G") && at(196, b"G") && at(388, b"G");
    let avi = at(0, b"RIFF") && at(8, b"AVI ");
    (video.iter().any(|magic| at(0, magic)) || quicktime || transport || avi).then_some(Video)
}

pub fn by_name(name: &str) -> EntryKind {
    let extension = extension(name);
    let is = |known: &[&str]| known.contains(&extension.as_str());
    if is(&PHOTOS) || is(&RAWS) {
        EntryKind::Photo
    } else if is(&VIDEOS) {
        EntryKind::Video
    } else if extension == "xmp" {
        EntryKind::Xmp
    } else {
        EntryKind::Other
    }
}

/// Whether a file of this name is what a camera's sensor recorded.
pub fn is_raw(name: &str) -> bool {
    RAWS.contains(&extension(name).as_str())
}

pub fn is_archive(name: &str) -> bool {
    ARCHIVES.contains(&extension(name).as_str())
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or_else(String::new, |(_, extension)| extension.to_ascii_lowercase())
}

/// Whether the beginning of a photo has a date in the form of Exif or of XMP's capture time.
pub fn photo_is_dated(head: &[u8]) -> bool {
    let digits = |bytes: &[u8]| bytes.iter().all(u8::is_ascii_digit);
    // Exif: `2019:07:01 12:00:00`. A clock that was never set reads as zeros.
    let exif = head.windows(19).any(|text| {
        text[4] == b':'
            && text[7] == b':'
            && text[10] == b' '
            && text[13] == b':'
            && text[16] == b':'
            && text[0] != b'0'
            && [0..4, 5..7, 8..10, 11..13, 14..16, 17..19].into_iter().all(|range| digits(&text[range]))
    });
    let named = |name: &[u8]| head.windows(name.len()).any(|text| text == name);
    exif || named(b"exif:DateTimeOriginal") || named(b"photoshop:DateCreated") || named(b"xmp:CreateDate")
}

/// Looks for the creation time in the header of an MP4 or `QuickTime` movie, which may be behind gigabytes of video.
/// The boxes before it are passed by their size.
#[derive(Debug, Default)]
pub struct MovieDate {
    /// Where the next box starts, and how much of the stream went by.
    next: u64,
    seen: u64,
    header: Vec<u8>,
    dated: Option<bool>,
}

impl MovieDate {
    /// The start of a box: its size and name, a long size, and the version and creation time of a movie header.
    const HEADER: usize = 32;

    pub fn feed(&mut self, bytes: &[u8]) {
        let start = self.seen;
        self.seen += bytes.len() as u64;
        while self.dated.is_none() {
            let Some(skip) = (self.next + self.header.len() as u64).checked_sub(start) else { return };
            let Some(rest) = usize::try_from(skip).ok().and_then(|skip| bytes.get(skip..)) else { return };
            self.header.extend_from_slice(&rest[..rest.len().min(Self::HEADER - self.header.len())]);
            if self.header.len() < Self::HEADER {
                return;
            }
            let before = self.next;
            self.dated = self.enter();
            // The next box may start within the bytes at hand.
            let passed = usize::try_from(self.next - before).unwrap_or(usize::MAX);
            self.header.drain(..passed.min(Self::HEADER));
        }
    }

    pub fn is_dated(&self) -> bool {
        self.dated == Some(true)
    }

    /// Goes on to the box behind the one in `header`, or to the first one in it; tells the date once it is known.
    fn enter(&mut self) -> Option<bool> {
        let number = |bytes: &[u8]| bytes.iter().fold(0_u64, |number, &byte| number << 8 | u64::from(byte));
        let (size, start) = match number(&self.header[..4]) {
            1 => (number(&self.header[8..16]), 16),
            size => (size, 8),
        };
        match &self.header[4..8] {
            b"moov" => self.next += start as u64,
            b"mvhd" => {
                let length = if self.header[start] == 1 { 8 } else { 4 };
                return Some(number(&self.header[start + 4..start + 4 + length]) != 0);
            }
            // The last box has no size, and a smaller one than its start is none.
            _ if size < start as u64 => return Some(false),
            _ => match self.next.checked_add(size) {
                Some(next) => self.next = next,
                None => return Some(false),
            },
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{EntryKind, MovieDate, is_archive, kind_of, photo_is_dated};

    #[test]
    fn a_file_that_is_still_loading_is_no_photo_yet() {
        for name in ["KRSXG5A.part", "IMG_1.HEIC.crdownload", "a.jpg.PART"] {
            assert_eq!(kind_of(b"\xff\xd8\xff\xe1", name), EntryKind::Other, "{name}");
        }
        assert_eq!(kind_of(b"\xff\xd8\xff\xe1", "part"), EntryKind::Photo);
    }

    #[test]
    fn files_are_told_by_their_bytes_before_their_name() {
        for (head, name, kind) in [
            (b"\xff\xd8\xff\xe1".as_slice(), "IMG_1", EntryKind::Photo),
            (b"\xff\xd8\xff\xe1", "IMG_1.HEIC", EntryKind::Photo),
            (b"\0\0\0\x18ftypheic", "IMG_1.jpg", EntryKind::Photo),
            (b"\0\0\0\x18ftypmp42", "PXL.MP", EntryKind::Video),
            (b"\0\0\0\x18ftypqt  ", "IMG_1.HEIC", EntryKind::Video),
            (b"\0\0\0\x18ftypM4A ", "voice.m4a", EntryKind::Other),
            (b"\0\0\0\x08wide\0\0", "old.mov", EntryKind::Video),
            (b"RIFF\0\0\0\0WEBPVP8 ", "a.webp", EntryKind::Photo),
            (b"RIFF\0\0\0\0AVI LIST", "a", EntryKind::Video),
            (b"RIFF\0\0\0\0WAVEfmt ", "a.wav", EntryKind::Other),
            (b"<html>", "archive_browser.html", EntryKind::Other),
            (b"<html>", "broken.jpg", EntryKind::Photo),
            (b"", "empty.mp4", EntryKind::Video),
        ] {
            assert_eq!(kind_of(head, name), kind, "{name}");
        }
        assert!(is_archive("old.ZIP") && is_archive("a.tar.gz") && !is_archive("zip"));
    }

    #[test]
    fn a_photo_with_a_date_in_its_metadata_is_dated() {
        assert!(photo_is_dated(b"Exif\0\0...2019:07:01 12:00:00\0"));
        assert!(photo_is_dated(b"<rdf exif:DateTimeOriginal=\"2019-07-01\">"));
        assert!(!photo_is_dated(b"0000:00:00 00:00:00"));
        assert!(!photo_is_dated(b"a photo at 12:00:00"));
        assert!(!photo_is_dated(b""));
    }

    fn movie(created: u32) -> Vec<u8> {
        let boxed = |name: &[u8], content: &[u8]| {
            let size = u32::try_from(content.len() + 8).expect("small").to_be_bytes();
            [&size, name, content].concat()
        };
        let header = boxed(b"mvhd", &[&[0; 4], created.to_be_bytes().as_slice(), &[0; 92]].concat());
        let long = [&1_u32.to_be_bytes(), b"mdat".as_slice(), &1016_u64.to_be_bytes(), &[7; 1000]].concat();
        [boxed(b"ftyp", b"qt  \0\0\0\0"), long, boxed(b"moov", &header)].concat()
    }

    #[test]
    fn the_date_of_a_movie_is_found_behind_its_pictures() {
        for (created, dated) in [(3_600_000_000, true), (0, false)] {
            let bytes = movie(created);
            for size in [1, 7, 33, 4096] {
                let mut date = MovieDate::default();
                bytes.chunks(size).for_each(|chunk| date.feed(chunk));
                assert_eq!(date.is_dated(), dated, "in chunks of {size}");
            }
        }
        let mut endless = MovieDate::default();
        endless.feed(&[0; 4096]);
        assert!(!endless.is_dated());
    }
}
