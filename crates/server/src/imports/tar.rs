//! Reading a tar archive front to back in constant memory: ustar, the long names of GNU tar and pax records. What
//! describes an entry is limited in size, so an archive cannot make the server hold it.

use std::io::{self, Read};

const BLOCK: usize = 512;
/// The most that is kept of a long name or of pax records.
const MAX_RECORDS: u64 = 64 * 1024;

/// What the archive says about an entry before its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub size: u64,
    pub modified_at: Option<i64>,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
    /// A symbolic or hard link.
    Link,
    /// A device, a sparse file or anything else that is not read.
    Other,
}

/// Reads one entry after another from `inner`. Between two calls of [`Tar::next`] it reads as the entry's bytes.
#[derive(Debug)]
pub struct Tar<R> {
    inner: R,
    /// The bytes of the current entry not read yet, and the padding behind them.
    left: u64,
    padding: u64,
}

/// What pax records and long names say about the entry behind them.
#[derive(Debug, Default)]
struct Extended {
    name: Option<Vec<u8>>,
    size: Option<u64>,
    modified_at: Option<i64>,
}

impl<R: Read> Tar<R> {
    pub fn new(inner: R) -> Self {
        Self { inner, left: 0, padding: 0 }
    }

    /// The next entry; `None` at the end of the archive. An archive that breaks off is an error.
    pub fn next(&mut self) -> io::Result<Option<Entry>> {
        let mut extended = Extended::default();
        loop {
            self.skip()?;
            let mut header = [0; BLOCK];
            self.inner.read_exact(&mut header)?;
            if header.iter().all(|&byte| byte == 0) {
                return Ok(None);
            }
            check(&header)?;
            let size = number(&header[124..136])?;
            let kind = header[156];
            // The size in pax records is that of the entry they describe, not of the records.
            let own = if matches!(kind, b'x' | b'g' | b'L' | b'K') { size } else { extended.size.unwrap_or(size) };
            // Beyond that no file is, and sums of sizes would overflow.
            if own > i64::MAX.unsigned_abs() {
                return Err(invalid("an entry is too large to be true"));
            }
            self.left = own;
            self.padding = own.next_multiple_of(BLOCK as u64) - own;
            match kind {
                b'x' => read_pax(&self.records()?, &mut extended)?,
                b'L' => {
                    let mut name = self.records()?;
                    name.truncate(name.iter().position(|&byte| byte == 0).unwrap_or(name.len()));
                    extended.name = Some(name);
                }
                // Defaults for all entries, and the target of a link: nothing that is needed.
                b'g' | b'K' => {}
                _ => {
                    return Ok(Some(Entry {
                        name: extended.name.unwrap_or_else(|| short_name(&header)),
                        size: own,
                        modified_at: extended.modified_at.or_else(|| number(&header[136..148]).ok()?.try_into().ok()),
                        kind: match kind {
                            0 | b'0' | b'7' => Kind::File,
                            b'5' => Kind::Directory,
                            b'1' | b'2' => Kind::Link,
                            _ => Kind::Other,
                        },
                    }));
                }
            }
        }
    }

    fn records(&mut self) -> io::Result<Vec<u8>> {
        if self.left > MAX_RECORDS {
            return Err(invalid("an entry is described at too great length"));
        }
        let mut records = Vec::new();
        self.read_to_end(&mut records)?;
        Ok(records)
    }

    /// Passes what is left of the current entry.
    fn skip(&mut self) -> io::Result<()> {
        let rest = self.left + self.padding;
        (self.left, self.padding) = (0, 0);
        if io::copy(&mut (&mut self.inner).take(rest), &mut io::sink())? < rest {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}

impl<R: Read> Read for Tar<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let most = usize::try_from(self.left).unwrap_or(usize::MAX).min(buffer.len());
        if most == 0 {
            return Ok(0);
        }
        let read = self.inner.read(&mut buffer[..most])?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= read as u64;
        Ok(read)
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Compares the header's checksum: the sum of its bytes with the checksum itself read as spaces.
fn check(header: &[u8; BLOCK]) -> io::Result<()> {
    let sum: u64 = header
        .iter()
        .enumerate()
        .map(|(index, &byte)| u64::from(if (148..156).contains(&index) { b' ' } else { byte }))
        .sum();
    if number(&header[148..156])? == sum { Ok(()) } else { Err(invalid("not a tar header")) }
}

/// A number of a header: octal digits, or big-endian behind a first byte with its highest bit set.
fn number(field: &[u8]) -> io::Result<u64> {
    let wrong = || invalid("a malformed number in a tar header");
    if let Some((&first, rest)) = field.split_first()
        && first & 0x80 != 0
    {
        // A negative number has all bits of the first byte set; none that is read here may be negative.
        return rest.iter().try_fold(u64::from(first & 0x7f), |number, &byte| {
            number.checked_mul(256).map(|number| number + u64::from(byte)).ok_or_else(wrong)
        });
    }
    let digits: Vec<u8> = field.iter().copied().filter(|byte| !matches!(byte, b' ' | 0)).collect();
    digits.iter().try_fold(0_u64, |number, &digit| match digit {
        b'0'..=b'7' => number.checked_mul(8).map(|number| number + u64::from(digit - b'0')).ok_or_else(wrong),
        _ => Err(wrong()),
    })
}

fn short_name(header: &[u8; BLOCK]) -> Vec<u8> {
    let text = |field: &[u8]| field.iter().copied().take_while(|&byte| byte != 0).collect::<Vec<u8>>();
    let name = text(&header[..100]);
    // GNU tar has other fields where ustar has the first part of a long path.
    let prefix = if &header[257..263] == b"ustar\0" { text(&header[345..500]) } else { Vec::new() };
    if prefix.is_empty() { name } else { [prefix, name].join(&b'/') }
}

/// Reads records of the form `<length> <key>=<value>\n`.
fn read_pax(mut records: &[u8], extended: &mut Extended) -> io::Result<()> {
    let wrong = || invalid("a malformed pax record");
    while !records.is_empty() {
        let space = records.iter().position(|&byte| byte == b' ').ok_or_else(wrong)?;
        let length: usize =
            std::str::from_utf8(&records[..space]).ok().and_then(|length| length.parse().ok()).ok_or_else(wrong)?;
        let record = records.get(space + 1..length).and_then(|record| record.strip_suffix(b"\n")).ok_or_else(wrong)?;
        records = &records[length..];
        let equals = record.iter().position(|&byte| byte == b'=').ok_or_else(wrong)?;
        let (key, value) = (&record[..equals], &record[equals + 1..]);
        let text = || std::str::from_utf8(value).ok();
        match key {
            b"path" => extended.name = Some(value.to_vec()),
            b"size" => extended.size = Some(text().and_then(|size| size.parse().ok()).ok_or_else(wrong)?),
            b"mtime" => {
                extended.modified_at = text().and_then(|time| time.split('.').next()?.parse().ok());
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use std::io::{Cursor, Read};

    use super::{BLOCK, Entry, Kind, Tar};

    /// A header for `size` bytes as GNU tar writes it.
    pub fn header(name: &[u8], size: u64, kind: u8) -> [u8; BLOCK] {
        let mut header = [0; BLOCK];
        let short = &name[..name.len().min(100)];
        header[..short.len()].copy_from_slice(short);
        header[100..108].copy_from_slice(b"0000644\0");
        header[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
        header[136..148].copy_from_slice(format!("{:011o}\0", 1_560_000_000).as_bytes());
        header[156] = kind;
        header[257..265].copy_from_slice(b"ustar  \0");
        seal(&mut header);
        header
    }

    fn seal(header: &mut [u8; BLOCK]) {
        header[148..156].fill(b' ');
        let sum: u64 = header.iter().map(|&byte| u64::from(byte)).sum();
        header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    }

    fn padded(bytes: &[u8]) -> Vec<u8> {
        let mut padded = bytes.to_vec();
        padded.resize(bytes.len().next_multiple_of(BLOCK), 0);
        padded
    }

    /// A tar archive of `files`, whose long names are written as GNU tar does.
    pub fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut archive = Vec::new();
        for (name, bytes) in files {
            if name.len() > 100 {
                archive.extend(header(b"././@LongLink", name.len() as u64 + 1, b'L'));
                archive.extend(padded(&[name.as_bytes(), b"\0"].concat()));
            }
            archive.extend(header(name.as_bytes(), bytes.len() as u64, b'0'));
            archive.extend(padded(bytes));
        }
        archive.extend([0; 2 * BLOCK]);
        archive
    }

    fn all(bytes: &[u8]) -> std::io::Result<Vec<(Entry, Vec<u8>)>> {
        let mut tar = Tar::new(Cursor::new(bytes));
        let mut entries = Vec::new();
        while let Some(entry) = tar.next()? {
            let mut content = Vec::new();
            tar.read_to_end(&mut content)?;
            entries.push((entry, content));
        }
        Ok(entries)
    }

    #[test]
    fn reads_short_and_long_names_and_their_bytes() {
        let long = format!("Takeout/Google Fotos/{}/a.jpg", "ä".repeat(90));
        let block = vec![7; BLOCK];
        let entries = all(&archive(&[("a.txt", b"hello"), (&long, &block), ("empty", b"")])).expect("an archive");

        let names: Vec<_> = entries.iter().map(|(entry, _)| String::from_utf8_lossy(&entry.name)).collect();
        assert_eq!(names, ["a.txt", long.as_str(), "empty"]);
        assert_eq!(entries[0].1, b"hello");
        assert_eq!(entries[1].1, block);
        assert_eq!(entries[0].0.modified_at, Some(1_560_000_000));
    }

    #[test]
    fn an_entry_left_unread_is_passed() {
        let bytes = archive(&[("a", &[1; 1000]), ("b", b"second")]);
        let mut tar = Tar::new(Cursor::new(bytes));
        tar.next().expect("an entry");
        let mut some = [0; 10];
        tar.read_exact(&mut some).expect("bytes");

        assert_eq!(tar.next().expect("an entry").expect("the second").name, b"b");
        let mut content = String::new();
        tar.read_to_string(&mut content).expect("bytes");
        assert_eq!(content, "second");
        assert_eq!(tar.next().expect("the end"), None);
    }

    #[test]
    fn pax_records_name_size_and_date_the_entry_behind_them() {
        let records = b"26 path=Takeout/\xc3\xbcber.jpg\n10 size=3\n19 mtime=1561.5432\n18 LIBARCHIVE.x=\xff\n";
        let mut bytes = header(b"PaxHeaders/x", records.len() as u64, b'x').to_vec();
        bytes.extend(padded(records));
        bytes.extend(header(b"short", 0, b'0'));
        bytes.extend(padded(b"abc"));
        bytes.extend([0; 2 * BLOCK]);

        let entries = all(&bytes).expect("an archive");

        assert_eq!(String::from_utf8_lossy(&entries[0].0.name), "Takeout/über.jpg");
        assert_eq!((entries[0].0.size, entries[0].0.modified_at), (3, Some(1561)));
        assert_eq!(entries[0].1, b"abc");
    }

    #[test]
    fn a_ustar_prefix_and_a_size_beyond_octal_are_understood() {
        let mut bytes = header(b"a.jpg", 0, b'0');
        bytes[257..265].copy_from_slice(b"ustar\x0000");
        bytes[345..352].copy_from_slice(b"Takeout");
        bytes[124..136].copy_from_slice(&[0x80, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0]);
        seal(&mut bytes);

        let entry = Tar::new(Cursor::new(bytes)).next().expect("a header").expect("an entry");

        assert_eq!((entry.name.as_slice(), entry.size), (b"Takeout/a.jpg".as_slice(), 3 << 32));
    }

    #[test]
    fn a_size_beyond_all_files_is_refused() {
        let mut bytes = header(b"a.jpg", 0, b'0');
        bytes[124..136].copy_from_slice(&[0x80, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        seal(&mut bytes);
        assert_eq!(all(&bytes).expect_err("refused").kind(), std::io::ErrorKind::InvalidData);

        let records = b"29 size=18446744073709551615\n";
        let mut bytes = header(b"PaxHeaders/x", records.len() as u64, b'x').to_vec();
        bytes.extend(padded(records));
        bytes.extend(header(b"a.jpg", 0, b'0'));
        assert_eq!(all(&bytes).expect_err("refused").kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn links_and_directories_are_told_from_files() {
        let mut bytes = Vec::new();
        for kind in *b"2153S0" {
            bytes.extend(header(b"x", 0, kind));
        }
        bytes.extend([0; 2 * BLOCK]);

        let kinds: Vec<Kind> = all(&bytes).expect("an archive").iter().map(|(entry, _)| entry.kind).collect();

        assert_eq!(kinds, [Kind::Link, Kind::Link, Kind::Directory, Kind::Other, Kind::Other, Kind::File]);
    }

    #[test]
    fn broken_archives_are_errors_and_long_descriptions_are_refused() {
        let whole = archive(&[("a", &[1; 1000])]);
        assert!(all(&whole[..700]).is_err(), "breaks off in an entry");
        assert!(all(&whole[..1536]).is_err(), "has no end");
        let mut damaged = whole;
        damaged[3] ^= 1;
        assert!(all(&damaged).is_err(), "a wrong checksum");
        assert!(all(b"not a tar").is_err());

        for kind in *b"xL" {
            let mut endless = header(b"x", 4 << 30, kind).to_vec();
            endless.extend([b'a'; 4096]);
            let error = all(&endless).expect_err("refused");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
        }
    }
}
