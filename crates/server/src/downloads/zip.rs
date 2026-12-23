//! A ZIP archive written front to back without seeking: files are stored as they are, each followed by a data
//! descriptor with its CRC-32, and ZIP64 records are added where sizes or offsets need them.

use jiff::Timestamp;
use jiff::tz::Offset;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const DATA_DESCRIPTOR: u32 = 0x0807_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIRECTORY: u32 = 0x0605_4b50;
const ZIP64_END_OF_CENTRAL_DIRECTORY: u32 = 0x0606_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;
const ZIP64_EXTRA: u16 = 0x0001;

/// The version that knows data descriptors and UTF-8 names, and the one that knows ZIP64.
const VERSION: u16 = 20;
const VERSION_ZIP64: u16 = 45;
/// Made on Unix, so unpackers take the permissions from the external attributes.
const MADE_BY: u16 = 3 << 8 | VERSION_ZIP64;
/// Sizes and CRC follow the data in a descriptor; the name is UTF-8.
const FLAGS: u16 = 1 << 3 | 1 << 11;
/// A regular file readable by everyone, writable by its owner.
const FILE_ATTRIBUTES: u32 = 0o100_644 << 16;
/// The most bytes that follow the data of a file.
pub const MAX_DESCRIPTOR: u64 = 24;
/// 1980-01-01 00:00, the earliest time a ZIP can hold.
const EARLIEST: DosTime = DosTime { date: 1 << 5 | 1, time: 0 };

/// A file of the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub modified: DosTime,
}

impl Entry {
    fn zip64(&self) -> bool {
        self.size >= u64::from(u32::MAX)
    }
}

/// A date and time in the MS-DOS format of ZIP headers: local time in two-second steps from 1980 to 2107.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DosTime {
    date: u16,
    time: u16,
}

impl DosTime {
    /// The time on the clock at capture, given as seconds as if it were UTC; times a ZIP cannot hold become
    /// [`EARLIEST`].
    #[must_use]
    pub fn from_local(seconds: Option<i64>) -> Self {
        let Some(local) = seconds.and_then(|seconds| Timestamp::from_second(seconds).ok()) else {
            return EARLIEST;
        };
        let at = Offset::UTC.to_datetime(local);
        let fields = (
            u16::try_from(at.year() - 1980),
            u16::try_from(at.month()),
            u16::try_from(at.day()),
            u16::try_from(at.hour()),
            u16::try_from(at.minute()),
            u16::try_from(at.second()),
        );
        match fields {
            (Ok(year), Ok(month), Ok(day), Ok(hour), Ok(minute), Ok(second)) if year <= 127 => {
                Self { date: year << 9 | month << 5 | day, time: hour << 11 | minute << 5 | (second / 2) }
            }
            _ => EARLIEST,
        }
    }
}

/// The records around the files of an archive, written in order: for each entry [`Archive::begin`], its bytes,
/// then [`Archive::finish`]; at the end [`Archive::end`].
#[derive(Debug, Default)]
pub struct Archive {
    offset: u64,
    central: Vec<u8>,
    entries: u64,
    /// Where the CRC of the latest central record goes, filled in by `finish`.
    crc_at: usize,
}

impl Archive {
    /// The local header of `entry`.
    pub fn begin(&mut self, entry: &Entry) -> Vec<u8> {
        let mut header = Vec::with_capacity(30 + entry.name.len() + 20);
        put32(&mut header, LOCAL_HEADER);
        put16(&mut header, if entry.zip64() { VERSION_ZIP64 } else { VERSION });
        put16(&mut header, FLAGS);
        put16(&mut header, 0);
        put16(&mut header, entry.modified.time);
        put16(&mut header, entry.modified.date);
        // CRC and sizes are left zero here and given in the data descriptor.
        put32(&mut header, 0);
        put32(&mut header, 0);
        put32(&mut header, 0);
        put16(&mut header, name_length(&entry.name));
        put16(&mut header, if entry.zip64() { 20 } else { 0 });
        header.extend_from_slice(entry.name.as_bytes());
        if entry.zip64() {
            put16(&mut header, ZIP64_EXTRA);
            put16(&mut header, 16);
            put64(&mut header, 0);
            put64(&mut header, 0);
        }
        self.central_record(entry);
        self.offset += len(&header);
        header
    }

    /// The data descriptor of `entry`, whose bytes with checksum `crc` were written after its header.
    pub fn finish(&mut self, entry: &Entry, crc: u32) -> Vec<u8> {
        let mut descriptor = Vec::with_capacity(24);
        put32(&mut descriptor, DATA_DESCRIPTOR);
        put32(&mut descriptor, crc);
        if entry.zip64() {
            put64(&mut descriptor, entry.size);
            put64(&mut descriptor, entry.size);
        } else {
            put32(&mut descriptor, saturated(entry.size));
            put32(&mut descriptor, saturated(entry.size));
        }
        self.central[self.crc_at..self.crc_at + 4].copy_from_slice(&crc.to_le_bytes());
        self.offset += entry.size + len(&descriptor);
        descriptor
    }

    /// The central directory and the end records.
    #[must_use]
    pub fn end(self) -> Vec<u8> {
        let (start, size) = (self.offset, len(&self.central));
        let mut end = self.central;
        let zip64 = self.entries >= u64::from(u16::MAX) || start >= u64::from(u32::MAX) || size >= u64::from(u32::MAX);
        if zip64 {
            let record = start + size;
            put32(&mut end, ZIP64_END_OF_CENTRAL_DIRECTORY);
            put64(&mut end, 44);
            put16(&mut end, MADE_BY);
            put16(&mut end, VERSION_ZIP64);
            put32(&mut end, 0);
            put32(&mut end, 0);
            put64(&mut end, self.entries);
            put64(&mut end, self.entries);
            put64(&mut end, size);
            put64(&mut end, start);
            put32(&mut end, ZIP64_LOCATOR);
            put32(&mut end, 0);
            put64(&mut end, record);
            put32(&mut end, 1);
        }
        let entries = u16::try_from(self.entries).unwrap_or(u16::MAX);
        put32(&mut end, END_OF_CENTRAL_DIRECTORY);
        put16(&mut end, 0);
        put16(&mut end, 0);
        put16(&mut end, entries);
        put16(&mut end, entries);
        put32(&mut end, saturated(size));
        put32(&mut end, saturated(start));
        put16(&mut end, 0);
        end
    }

    fn central_record(&mut self, entry: &Entry) {
        let sizes = entry.zip64();
        let offset = self.offset >= u64::from(u32::MAX);
        let extra = if sizes { 16 } else { 0 } + if offset { 8 } else { 0 };
        let record = &mut self.central;
        put32(record, CENTRAL_HEADER);
        put16(record, MADE_BY);
        put16(record, if sizes || offset { VERSION_ZIP64 } else { VERSION });
        put16(record, FLAGS);
        put16(record, 0);
        put16(record, entry.modified.time);
        put16(record, entry.modified.date);
        self.crc_at = record.len();
        put32(record, 0);
        put32(record, saturated(entry.size));
        put32(record, saturated(entry.size));
        put16(record, name_length(&entry.name));
        put16(record, if extra > 0 { extra + 4 } else { 0 });
        put16(record, 0);
        put16(record, 0);
        put16(record, 0);
        put32(record, FILE_ATTRIBUTES);
        put32(record, saturated(self.offset));
        record.extend_from_slice(entry.name.as_bytes());
        if extra > 0 {
            put16(record, ZIP64_EXTRA);
            put16(record, extra);
            if sizes {
                put64(record, entry.size);
                put64(record, entry.size);
            }
            if offset {
                put64(record, self.offset);
            }
        }
        self.entries += 1;
    }
}

/// The length of the archive of `entries`, as [`Archive`] writes it.
#[must_use]
pub fn length(entries: &[Entry]) -> u64 {
    let mut archive = Archive::default();
    let mut total = 0;
    for entry in entries {
        total += len(&archive.begin(entry)) + entry.size + len(&archive.finish(entry, 0));
    }
    total + len(&archive.end())
}

/// Names are cut to fit their 16-bit length field by whoever builds the entries.
fn name_length(name: &str) -> u16 {
    u16::try_from(name.len()).unwrap_or(u16::MAX)
}

fn saturated(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn len(bytes: &[u8]) -> u64 {
    // A `usize` always fits in a `u64` on the platforms the server builds for.
    bytes.len() as u64
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor, Read, Seek, SeekFrom};

    use ::zip::ZipArchive;

    use super::{Archive, DosTime, EARLIEST, Entry, length};

    const GIB: u64 = 1 << 30;

    fn entry(name: &str, size: u64, modified: DosTime) -> Entry {
        Entry { name: name.to_owned(), size, modified }
    }

    /// 2023-05-01 12:34:56 on the clock.
    const MAY_DAY: i64 = 1_682_944_496;

    #[test]
    fn an_unzipper_reads_back_names_bytes_times_and_permissions() {
        let files: [(&str, &[u8]); 3] =
            [("IMG_0001.jpg", b"first photo"), ("Ferien Süd.heic", b""), ("a.mov", b"video")];
        let modified = DosTime::from_local(Some(MAY_DAY));
        let entries: Vec<Entry> = files.iter().map(|(name, bytes)| entry(name, bytes.len() as u64, modified)).collect();
        let mut archive = Archive::default();
        let mut bytes = Vec::new();
        for (entry, (_, content)) in entries.iter().zip(files) {
            bytes.extend(archive.begin(entry));
            bytes.extend_from_slice(content);
            bytes.extend(archive.finish(entry, crc32fast::hash(content)));
        }
        bytes.extend(archive.end());

        assert_eq!(length(&entries), bytes.len() as u64);
        let mut zip = ZipArchive::new(Cursor::new(bytes)).expect("a ZIP archive");
        assert_eq!(zip.len(), 3);
        for (index, (name, content)) in files.iter().enumerate() {
            let mut file = zip.by_index(index).expect("an entry");
            assert_eq!(file.name().expect("a name"), *name);
            assert_eq!(file.unix_mode(), Some(0o100_644));
            let time = file.last_modified().expect("a time");
            assert_eq!(
                (time.year(), time.month(), time.day(), time.hour(), time.minute(), time.second()),
                (2023, 5, 1, 12, 34, 56)
            );
            let mut read = Vec::new();
            // Reading to the end checks the CRC.
            file.read_to_end(&mut read).expect("the bytes");
            assert_eq!(read, *content);
        }
    }

    #[test]
    fn an_empty_archive_is_just_its_end() {
        let end = Archive::default().end();

        assert_eq!(length(&[]), end.len() as u64);
        assert_eq!(ZipArchive::new(Cursor::new(end)).expect("a ZIP archive").len(), 0);
    }

    #[test]
    fn dos_times_hold_1980_to_2107_in_two_second_steps() {
        assert_eq!(DosTime::from_local(None), EARLIEST);
        assert_eq!(DosTime::from_local(Some(315_532_799)), EARLIEST, "a second before 1980");
        assert_eq!(DosTime::from_local(Some(315_532_800)), EARLIEST);
        assert_eq!(
            DosTime::from_local(Some(4_354_819_199)),
            DosTime { date: (127 << 9) + (12 << 5) + 31, time: (23 << 11) + (59 << 5) + 29 }
        );
        assert_eq!(DosTime::from_local(Some(4_354_819_200)), EARLIEST, "2108");
        assert_eq!(DosTime::from_local(Some(i64::MAX)), EARLIEST);
    }

    /// An archive of `entries` with their bytes left out, read as zeros.
    struct Sparse {
        parts: Vec<(u64, Vec<u8>)>,
        length: u64,
        position: u64,
    }

    impl Sparse {
        fn of(entries: &[Entry]) -> Self {
            let mut archive = Archive::default();
            let (mut parts, mut at) = (Vec::new(), 0);
            let mut add = |bytes: Vec<u8>, skip: u64, parts: &mut Vec<(u64, Vec<u8>)>| {
                let next = at + bytes.len() as u64 + skip;
                parts.push((at, bytes));
                at = next;
            };
            for entry in entries {
                add(archive.begin(entry), entry.size, &mut parts);
                add(archive.finish(entry, 0), 0, &mut parts);
            }
            add(archive.end(), 0, &mut parts);
            Self { parts, length: at, position: 0 }
        }
    }

    impl Read for Sparse {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let wanted = buf.len().min(usize::try_from(self.length - self.position).unwrap_or(usize::MAX));
            let buf = &mut buf[..wanted];
            buf.fill(0);
            for (start, bytes) in &self.parts {
                let end = start + bytes.len() as u64;
                let (from, to) = (self.position.max(*start), (self.position + wanted as u64).min(end));
                if from < to {
                    let source = &bytes[usize::try_from(from - start).unwrap()..usize::try_from(to - start).unwrap()];
                    let at = usize::try_from(from - self.position).unwrap();
                    buf[at..at + source.len()].copy_from_slice(source);
                }
            }
            self.position += wanted as u64;
            Ok(wanted)
        }
    }

    impl Seek for Sparse {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.position = match to {
                SeekFrom::Start(at) => at,
                SeekFrom::End(delta) => self.length.checked_add_signed(delta).expect("within the archive"),
                SeekFrom::Current(delta) => self.position.checked_add_signed(delta).expect("within the archive"),
            };
            Ok(self.position)
        }
    }

    #[test]
    fn files_and_offsets_past_four_gib_are_written_as_zip64() {
        let modified = DosTime::from_local(Some(MAY_DAY));
        let entries = [entry("big.mov", 5 * GIB, modified), entry("after.jpg", 3, modified)];
        let sparse = Sparse::of(&entries);
        let total = sparse.length;

        assert_eq!(length(&entries), total);
        let mut zip = ZipArchive::new(sparse).expect("a ZIP64 archive");
        let big = zip.by_index_raw(0).expect("the big file");
        assert_eq!((big.size(), big.header_start()), (5 * GIB, 0));
        drop(big);
        let after = zip.by_index_raw(1).expect("the file after it");
        assert_eq!(after.size(), 3);
        assert_eq!(after.header_start(), 30 + 7 + 20 + 5 * GIB + 24);
    }

    #[test]
    fn an_archive_that_ends_below_four_gib_needs_no_zip64() {
        let entries = [entry("almost.mov", u64::from(u32::MAX) - 100, EARLIEST)];
        let mut archive = Archive::default();

        assert_eq!(archive.begin(&entries[0]).len(), 30 + 10);
        assert_eq!(archive.finish(&entries[0], 0).len(), 16);
        assert_eq!(archive.end().len(), 46 + 10 + 22);
        let mut zip = ZipArchive::new(Sparse::of(&entries)).expect("a ZIP archive");
        assert_eq!(zip.by_index_raw(0).expect("the file").size(), u64::from(u32::MAX) - 100);
    }

    #[test]
    fn a_directory_past_four_gib_gets_zip64_end_records() {
        let entries = [entry("almost.mov", u64::from(u32::MAX) - 1, EARLIEST)];
        let mut archive = Archive::default();
        archive.begin(&entries[0]);
        archive.finish(&entries[0], 0);

        assert_eq!(archive.end().len(), 46 + 10 + 56 + 20 + 22);
        let mut zip = ZipArchive::new(Sparse::of(&entries)).expect("a ZIP64 archive");
        assert_eq!(zip.by_index_raw(0).expect("the file").size(), u64::from(u32::MAX) - 1);
    }
}
