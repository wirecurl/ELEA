//! Reading the archives of an import: ZIP, ZIP64 included, and gzipped tar. Nothing is ever unpacked to the path an
//! archive names; an entry is only read as a stream of bytes, never longer than the archive said, and an archive that
//! promises far more than it can hold is refused.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::ops::ControlFlow;
use std::rc::Rc;

use elea_protocol::ImportReason;
use flate2::bufread::MultiGzDecoder;
use zip::result::ZipError;
use zip::{CompressionMethod, ZipArchive};

use super::tar::{self, Tar};

/// The most entries of one archive.
const MAX_ENTRIES: u64 = 200_000;
/// The most bytes that are read to open a ZIP. Its directory is held in memory and may be as large as the file;
/// [`MAX_ENTRIES`] of the usual length take half of this.
const MAX_DIRECTORY: u64 = 64 << 20;
/// An archive holds at most this many times its own size, plus an allowance for small ones. Photos hardly shrink;
/// blank scans do, a bomb does far more.
const MAX_RATIO: u64 = 200;
const ALLOWANCE: u64 = 1 << 30;
/// How the files of a ZIP may be packed.
const METHODS: [CompressionMethod; 3] =
    [CompressionMethod::STORE, CompressionMethod::DEFLATE, CompressionMethod::DEFLATE64];
const BUFFER: usize = 256 * 1024;

/// Whether a file of this name is an archive Elea opens.
pub fn is_opened(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".zip", ".tgz", ".tar.gz"].iter().any(|extension| lower.ends_with(extension))
}

/// A file in an archive, before its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// Its place in the archive, the same each time the archive is read.
    pub position: i64,
    pub name: String,
    pub size: u64,
    pub modified_at: Option<i64>,
    /// Why its bytes cannot be read; then there are none.
    pub obstacle: Option<ImportReason>,
}

/// Why an archive could not be read to its end.
#[derive(Debug)]
pub enum Failure {
    /// The bytes are not an archive, or not all of one.
    Broken(io::Error),
    /// It has more entries or bytes than an honest archive of its size.
    Excessive,
    /// The server could not read the file at all.
    Unavailable(io::Error),
}

pub type Visit<'a> = dyn FnMut(Head, &mut dyn Read) -> ControlFlow<()> + 'a;

/// Calls `visit` with the files of the archive that are `wanted` by their position, in the order of the archive,
/// until it breaks. Blocks.
pub fn walk(mut file: File, wanted: &dyn Fn(i64) -> bool, visit: &mut Visit<'_>) -> Result<(), Failure> {
    let length = file.metadata().map_err(Failure::Unavailable)?.len();
    let most = length.saturating_mul(MAX_RATIO).saturating_add(ALLOWANCE);
    let mut magic = [0; 2];
    file.read_exact(&mut magic).map_err(Failure::Broken)?;
    file.rewind().map_err(Failure::Unavailable)?;
    if magic == [0x1f, 0x8b] {
        walk_tar(MultiGzDecoder::new(BufReader::with_capacity(BUFFER, file)), most, wanted, visit)
    } else {
        walk_zip(file, length, most, wanted, visit)
    }
}

fn walk_tar(
    unpacked: impl Read,
    most: u64,
    wanted: &dyn Fn(i64) -> bool,
    visit: &mut Visit<'_>,
) -> Result<(), Failure> {
    let mut tar = Tar::new(Limited { inner: unpacked, left: most });
    let failure = |error: io::Error| if excessive(&error) { Failure::Excessive } else { Failure::Broken(error) };
    let mut position = 0_i64;
    while let Some(entry) = tar.next().map_err(failure)? {
        let obstacle = match entry.kind {
            tar::Kind::Directory => continue,
            tar::Kind::File => None,
            tar::Kind::Link => Some(ImportReason::Link),
            tar::Kind::Other => Some(ImportReason::Broken),
        };
        if position.unsigned_abs() >= MAX_ENTRIES {
            return Err(Failure::Excessive);
        }
        if wanted(position) {
            let head = Head {
                position,
                name: String::from_utf8_lossy(&entry.name).into_owned(),
                size: entry.size,
                modified_at: entry.modified_at,
                obstacle,
            };
            if visit(head, &mut tar).is_break() {
                return Ok(());
            }
        }
        position += 1;
    }
    Ok(())
}

fn walk_zip(
    file: File,
    length: u64,
    most: u64,
    wanted: &dyn Fn(i64) -> bool,
    visit: &mut Visit<'_>,
) -> Result<(), Failure> {
    let left = Rc::new(Cell::new(MAX_DIRECTORY));
    let metered = Metered { inner: file, left: Rc::clone(&left) };
    let mut archive = ZipArchive::new(BufReader::with_capacity(BUFFER, metered)).map_err(broken)?;
    left.set(u64::MAX);
    if archive.len() as u64 > MAX_ENTRIES {
        return Err(Failure::Excessive);
    }
    let (mut promised, mut packed) = (0_u64, 0_u64);
    for index in 0..archive.len() {
        let entry = archive.by_index_data(index).map_err(broken)?;
        promised = promised.saturating_add(entry.size());
        packed = packed.saturating_add(entry.compressed_size());
    }
    // Entries that share their bytes would have the same ones unpacked over and over.
    if promised > most || packed > length {
        return Err(Failure::Excessive);
    }
    for index in 0..archive.len() {
        let position = i64::try_from(index).map_err(|error| Failure::Broken(io::Error::other(error)))?;
        let entry = archive.by_index_data(index).map_err(broken)?;
        if entry.is_dir() || !wanted(position) {
            continue;
        }
        // Many tools write UTF-8 without saying so; what is not UTF-8 is in the code page of MS-DOS.
        let name = match std::str::from_utf8(entry.name_raw()) {
            Ok(name) => name.to_owned(),
            Err(_) => entry.name().map_or_else(|_| lossy(entry.name_raw()), std::borrow::Cow::into_owned),
        };
        let mut head = Head {
            position,
            name,
            size: entry.size(),
            modified_at: entry.last_modified().and_then(seconds),
            obstacle: if entry.encrypted() {
                Some(ImportReason::Encrypted)
            } else if entry.is_symlink() {
                Some(ImportReason::Link)
            } else if !METHODS.contains(&entry.compression()) {
                Some(ImportReason::UnsupportedCompression)
            } else {
                None
            },
        };
        let content = if head.obstacle.is_none() { archive.by_index(index) } else { Err(ZipError::FileNotFound) };
        let flow = if let Ok(content) = content {
            let mut content = Limited { inner: content, left: head.size };
            visit(head, &mut content)
        } else {
            head.obstacle.get_or_insert(ImportReason::Broken);
            visit(head, &mut io::empty())
        };
        if flow.is_break() {
            return Ok(());
        }
    }
    Ok(())
}

fn lossy(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

fn broken(error: ZipError) -> Failure {
    match error {
        ZipError::Io(error) if excessive(&error) => Failure::Excessive,
        ZipError::Io(error) => Failure::Broken(error),
        error => Failure::Broken(io::Error::other(error)),
    }
}

/// The time on the clock of whoever packed it, as if it were UTC: a ZIP names no time zone.
fn seconds(at: zip::DateTime) -> Option<i64> {
    let (year, month, day) =
        (i16::try_from(at.year()).ok()?, i8::try_from(at.month()).ok()?, i8::try_from(at.day()).ok()?);
    let (hour, minute, second) =
        (i8::try_from(at.hour()).ok()?, i8::try_from(at.minute()).ok()?, i8::try_from(at.second()).ok()?);
    let local = jiff::civil::DateTime::new(year, month, day, hour, minute, second, 0).ok()?;
    Some(jiff::tz::Offset::UTC.to_timestamp(local).ok()?.as_second())
}

/// Fails once more was read than what is left, wherever in the file.
struct Metered {
    inner: File,
    left: Rc<Cell<u64>>,
}

impl Read for Metered {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        let left = self.left.get().checked_sub(read as u64);
        self.left.set(left.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, TooLong))?);
        Ok(read)
    }
}

impl Seek for Metered {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

/// Reads at most `left` bytes and fails when there are more.
struct Limited<R> {
    inner: R,
    left: u64,
}

#[derive(Debug)]
struct TooLong;

impl std::fmt::Display for TooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("there are more bytes than there should be")
    }
}

impl std::error::Error for TooLong {}

fn excessive(error: &io::Error) -> bool {
    error.get_ref().is_some_and(<dyn std::error::Error + Send + Sync>::is::<TooLong>)
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            // The end is only known by reading on, which also has the checksum compared.
            return match self.inner.read(&mut [0])? {
                0 => Ok(0),
                _ => Err(io::Error::new(io::ErrorKind::InvalidData, TooLong)),
            };
        }
        let most = usize::try_from(self.left).unwrap_or(usize::MAX).min(buffer.len());
        let read = self.inner.read(&mut buffer[..most])?;
        self.left -= read as u64;
        Ok(read)
    }
}

#[cfg(test)]
pub mod tests {
    use std::io::{Cursor, Write};
    use std::ops::ControlFlow;

    use elea_protocol::ImportReason;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::{Failure, Head, MAX_ENTRIES, tar, walk, walk_tar};

    pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        zip_with(files, SimpleFileOptions::default())
    }

    fn zip_with(files: &[(&str, &[u8])], options: SimpleFileOptions) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            if name.ends_with('/') {
                writer.add_directory(*name, options).expect("a directory");
            } else {
                writer.start_file(*name, options).expect("an entry");
                writer.write_all(bytes).expect("bytes");
            }
        }
        writer.finish().expect("an archive").into_inner()
    }

    pub fn tgz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&tar::tests::archive(files)).expect("bytes");
        encoder.finish().expect("an archive")
    }

    type Entries = Vec<(Head, Result<Vec<u8>, std::io::ErrorKind>)>;

    fn read(bytes: &[u8]) -> (Entries, Result<(), Failure>) {
        read_wanted(bytes, &|_| true)
    }

    fn read_wanted(bytes: &[u8], wanted: &dyn Fn(i64) -> bool) -> (Entries, Result<(), Failure>) {
        let file = tempfile::NamedTempFile::new().expect("a file");
        std::fs::write(file.path(), bytes).expect("written");
        let mut entries = Vec::new();
        let walked = walk(file.reopen().expect("the file"), wanted, &mut |head, content| {
            let mut read = Vec::new();
            let result = content.read_to_end(&mut read).map(|_| read).map_err(|error| error.kind());
            entries.push((head, result));
            ControlFlow::Continue(())
        });
        (entries, walked)
    }

    /// Replaces every occurrence, of which there must be some.
    fn patch(bytes: &mut [u8], from: &[u8], to: &[u8]) {
        assert_eq!(from.len(), to.len());
        let places: Vec<usize> =
            bytes.windows(from.len()).enumerate().filter(|(_, at)| *at == from).map(|(at, _)| at).collect();
        assert!(!places.is_empty(), "nothing to replace");
        for at in places {
            bytes[at..at + to.len()].copy_from_slice(to);
        }
    }

    #[test]
    fn both_kinds_of_archive_give_their_files_with_their_positions() {
        let files: &[(&str, &[u8])] =
            &[("Takeout/", b""), ("Takeout/a.jpg", b"first"), ("Takeout/b.jpg", b""), ("Takeout/Größe.jpg", b"third")];
        let large = zip_with(files, SimpleFileOptions::default().large_file(true));
        for (bytes, first) in [(zip(files), 1), (large, 1), (tgz(&files[1..]), 0)] {
            let (entries, walked) = read(&bytes);
            assert!(walked.is_ok(), "{walked:?}");
            let found: Vec<_> = entries
                .iter()
                .map(|(head, content)| (head.position - first, head.name.as_str(), content.clone()))
                .collect();
            assert_eq!(
                found,
                [
                    (0, "Takeout/a.jpg", Ok(b"first".to_vec())),
                    (1, "Takeout/b.jpg", Ok(Vec::new())),
                    (2, "Takeout/Größe.jpg", Ok(b"third".to_vec())),
                ]
            );
            assert!(entries.iter().all(|(head, _)| head.obstacle.is_none() && head.modified_at.is_some()));
            let (last, _) = read_wanted(&bytes, &|position| position == first + 2);
            assert_eq!((last.len(), last[0].1.clone()), (1, Ok(b"third".to_vec())));
        }
    }

    #[test]
    fn names_in_other_encodings_can_be_read() {
        let mut dos = zip(&[("Gr__e.jpg", b"x")]);
        patch(&mut dos, b"Gr__e.jpg", b"Gr\x94\xe1e.jpg");
        assert_eq!(read(&dos).0[0].0.name, "Größe.jpg");

        // UTF-8 without the flag that says so.
        let mut unsaid = zip(&[("Gr____e.jpg", b"x")]);
        patch(&mut unsaid, b"Gr____e.jpg", "Größe.jpg".as_bytes());
        assert_eq!(read(&unsaid).0[0].0.name, "Größe.jpg");
    }

    #[test]
    fn what_cannot_be_read_says_why_and_the_rest_still_can() {
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let plain = zip_with(&[("a.jpg", b"first"), ("b.jpg", b"second")], stored);

        let mut damaged = plain.clone();
        patch(&mut damaged, b"first", b"fXrst");
        let (entries, walked) = read(&damaged);
        assert!(walked.is_ok());
        assert!(entries[0].1.is_err());
        assert_eq!(entries[1].1, Ok(b"second".to_vec()));

        let central = plain.windows(4).position(|at| at == b"PK\x01\x02").expect("a directory");
        let mut encrypted = plain.clone();
        encrypted[6] |= 1;
        encrypted[central + 8] |= 1;
        let (entries, _) = read(&encrypted);
        assert_eq!(entries[0].0.obstacle, Some(ImportReason::Encrypted));
        assert_eq!((entries[1].0.obstacle, entries[1].1.clone()), (None, Ok(b"second".to_vec())));

        let mut packed = plain;
        packed[8] = 98;
        packed[central + 10] = 98;
        let (entries, _) = read(&packed);
        assert_eq!(entries[0].0.obstacle, Some(ImportReason::UnsupportedCompression));
        assert_eq!(entries[1].1, Ok(b"second".to_vec()));
    }

    #[test]
    fn links_are_named_and_not_followed() {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.add_symlink("a.jpg", "/etc/passwd", SimpleFileOptions::default()).expect("a link");
        let (entries, _) = read(&writer.finish().expect("an archive").into_inner());
        assert_eq!((entries[0].0.obstacle, entries[0].1.clone()), (Some(ImportReason::Link), Ok(Vec::new())));
    }

    #[test]
    fn archives_that_are_none_or_break_off_are_broken() {
        let whole = zip(&[("a.jpg", b"first")]);
        for bytes in
            [b"".as_slice(), b"x", b"<html>not an archive</html>", &whole[..whole.len() - 30], &[0x1f, 0x8b, 8]]
        {
            assert!(matches!(read(bytes).1, Err(Failure::Broken(_))), "{} bytes", bytes.len());
        }
        let tarred = tgz(&[("a.jpg", b"first"), ("b.jpg", &vec![7; 100_000])]);
        let (entries, walked) = read(&tarred[..tarred.len() - 20]);
        assert!(matches!(walked, Err(Failure::Broken(_))));
        assert_eq!(entries[0].1, Ok(b"first".to_vec()));
    }

    #[test]
    fn bombs_are_refused_before_they_go_off() {
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut bomb = zip_with(&[("a.jpg", b"first"), ("b.jpg", b"second")], stored);
        // The directory promises almost 4 GiB in an archive of a few hundred bytes.
        let central = bomb.windows(4).position(|at| at == b"PK\x01\x02").expect("a directory");
        bomb[central + 24..central + 28].copy_from_slice(&0xffff_fff0_u32.to_le_bytes());
        assert!(matches!(read(&bomb), (entries, Err(Failure::Excessive)) if entries.is_empty()));

        let unpacked = tar::tests::archive(&[("a.jpg", &[0; 4096])]);
        for (most, holds) in [(unpacked.len() as u64, true), (2048, false)] {
            let walked = walk_tar(unpacked.as_slice(), most, &|_| true, &mut |_, content| {
                let _ = std::io::copy(content, &mut std::io::sink());
                ControlFlow::Continue(())
            });
            assert_eq!(walked.is_ok(), holds);
            assert!(holds || matches!(walked, Err(Failure::Excessive)));
        }
    }

    #[test]
    fn entries_cannot_share_their_bytes() {
        let mut shared = zip(&[("a.jpg", b"first"), ("b.jpg", b"second")]);
        let central = shared.windows(4).position(|at| at == b"PK\x01\x02").expect("a directory");
        let all = u32::try_from(shared.len()).expect("a small archive");
        shared[central + 20..central + 24].copy_from_slice(&all.to_le_bytes());
        assert!(matches!(read(&shared), (entries, Err(Failure::Excessive)) if entries.is_empty()));
    }

    /// A ZIP of nothing but its directory, with a comment of `comment` bytes on each of its empty entries.
    fn directory(entries: u32, comment: u16) -> Vec<u8> {
        let mut bytes = Vec::new();
        for entry in 0..entries {
            let mut header = [0; 46];
            header[..4].copy_from_slice(b"PK\x01\x02");
            header[28] = 8;
            header[32..34].copy_from_slice(&comment.to_le_bytes());
            bytes.extend(header);
            bytes.extend(format!("{entry:08}").as_bytes());
            bytes.resize(bytes.len() + usize::from(comment), b' ');
        }
        let (size, count) = (bytes.len() as u64, u64::from(entries));
        let mut end = [0; 56 + 20 + 22];
        end[..4].copy_from_slice(b"PK\x06\x06");
        end[4..12].copy_from_slice(&44_u64.to_le_bytes());
        for (at, value) in [(24, count), (32, count), (40, size)] {
            end[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        end[56..60].copy_from_slice(b"PK\x06\x07");
        end[64..72].copy_from_slice(&size.to_le_bytes());
        end[72] = 1;
        end[76..80].copy_from_slice(b"PK\x05\x06");
        end[84..96].fill(0xff);
        bytes.extend(end);
        bytes
    }

    #[test]
    fn a_directory_too_large_to_hold_is_refused() {
        let most = u32::try_from(MAX_ENTRIES).expect("a count");
        let (entries, walked) = read(&directory(most, 0));
        assert!(walked.is_ok(), "{walked:?}");
        assert_eq!(entries.len(), 200_000);
        assert!(matches!(read(&directory(most + 1, 0)).1, Err(Failure::Excessive)));
        assert!(matches!(read(&directory(1100, u16::MAX)).1, Err(Failure::Excessive)));
    }

    #[test]
    fn a_file_longer_than_the_archive_says_is_damaged() {
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut longer = zip_with(&[("a.jpg", b"first")], stored);
        let central = longer.windows(4).position(|at| at == b"PK\x01\x02").expect("a directory");
        longer[central + 24..central + 28].copy_from_slice(&3_u32.to_le_bytes());
        assert_eq!(read(&longer).0[0].1, Err(std::io::ErrorKind::InvalidData));
    }
}
