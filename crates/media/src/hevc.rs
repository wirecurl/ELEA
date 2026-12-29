//! What stands beside the pictures of an HEVC video in an MP4. A camera may write anything there, and ffmpeg takes it
//! over.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// More than the index of a video of a day.
const MAX_INDEX: u64 = 256 << 20;
/// The units a decoder needs: the parameter sets of the video, its sequences and its pictures.
const PARAMETER_SETS: std::ops::RangeInclusive<u8> = 32..=34;
/// The bytes before the boxes in a description of a sample, and in the list of them.
const SAMPLE_ENTRY: usize = 78;
const SAMPLE_LIST: usize = 8;
/// The bytes before the arrays of units.
const CONFIGURATION: usize = 22;

/// Takes everything but the parameter sets out of the configuration of the video in the MP4 at `path`, which ffmpeg made.
/// The boxes keep their places. Fails when the file is not built as expected. Blocks.
pub(crate) fn keep_parameter_sets(path: &Path) -> io::Result<()> {
    let file = File::options().read(true).write(true).open(path)?;
    let (start, index) = index(&file)?;
    let configuration = find(&index).ok_or_else(|| unexpected("no configuration of the video"))?;
    let kept = without_messages(&index[configuration.clone()]).ok_or_else(|| unexpected("an odd configuration"))?;
    if kept.len() == configuration.len() {
        return Ok(());
    }
    // What is left over becomes a box that says it is empty.
    let left = configuration.len() - kept.len();
    let (Ok(size), Ok(empty), true) = (u32::try_from(kept.len() + 8), u32::try_from(left), left >= 8) else {
        return Err(unexpected("too little to take out"));
    };
    let begin = configuration.start - 8;
    let boxes = [&size.to_be_bytes(), b"hvcC".as_slice(), &kept, &empty.to_be_bytes(), b"free", &vec![0; left - 8]];
    let boxes = boxes.concat();
    file.write_all_at(&boxes, start + u64::try_from(begin).map_err(io::Error::other)?)
}

/// The content of the index and where it starts.
fn index(file: &File) -> io::Result<(u64, Vec<u8>)> {
    let end = file.metadata()?.len();
    let mut at = 0;
    while at < end {
        let mut head = [0; 16];
        file.read_exact_at(&mut head[..8], at)?;
        let [a, b, c, d, kind @ ..] = head;
        let mut size = u64::from(u32::from_be_bytes([a, b, c, d]));
        let mut start = at + 8;
        if size == 1 {
            file.read_exact_at(&mut head[8..], at + 8)?;
            size = u64::from_be_bytes(*head.last_chunk().unwrap_or(&[0; 8]));
            start += 8;
        }
        let length = size.checked_sub(start - at).ok_or_else(|| unexpected("a box without an end"))?;
        if kind.starts_with(b"moov") {
            if length > MAX_INDEX {
                return Err(unexpected("too long an index"));
            }
            let mut index = vec![0; usize::try_from(length).map_err(io::Error::other)?];
            file.read_exact_at(&mut index, start)?;
            return Ok((start, index));
        }
        at = start + length;
    }
    Err(unexpected("no index"))
}

/// Where in the index the configuration of the only video lies.
fn find(index: &[u8]) -> Option<std::ops::Range<usize>> {
    let mut tracks = boxes(index, 0..index.len()).filter(|(kind, _)| kind == b"trak").map(|(_, track)| track);
    tracks.find_map(|track| {
        let inner = ["mdia", "minf", "stbl", "stsd"].iter().try_fold(track, |outer, name| {
            boxes(index, outer).find(|(kind, _)| kind == name.as_bytes()).map(|(_, inner)| inner)
        })?;
        let (_, sample) = boxes(index, inner.start.checked_add(SAMPLE_LIST)?..inner.end).next()?;
        boxes(index, sample.start.checked_add(SAMPLE_ENTRY)?..sample.end)
            .find(|(kind, _)| kind == b"hvcC")
            .map(|(_, configuration)| configuration)
    })
}

/// The kinds and the contents of the boxes that lie in `range`, up to one that does not fit.
fn boxes(bytes: &[u8], range: std::ops::Range<usize>) -> impl Iterator<Item = ([u8; 4], std::ops::Range<usize>)> {
    let mut at = range.start;
    std::iter::from_fn(move || {
        let head: &[u8; 8] = bytes.get(at..range.end)?.first_chunk()?;
        let [a, b, c, d, kind @ ..] = *head;
        let size = usize::try_from(u32::from_be_bytes([a, b, c, d])).ok()?;
        let content = at + 8..at.checked_add(size).filter(|&end| size >= 8 && end <= range.end)?;
        at = content.end;
        Some((kind, content))
    })
}

/// The configuration with nothing but its parameter sets. `None` when it is not one.
fn without_messages(configuration: &[u8]) -> Option<Vec<u8>> {
    let (head, rest) = configuration.split_at_checked(CONFIGURATION)?;
    let (&count, mut rest) = rest.split_first()?;
    let mut arrays = Vec::new();
    let mut kept = 0_u8;
    for _ in 0..count {
        let whole = rest;
        let (&[kind, high, low], mut units) = rest.split_first_chunk()?;
        for _ in 0..u16::from_be_bytes([high, low]) {
            let (length, unit) = units.split_first_chunk()?;
            units = unit.get(usize::from(u16::from_be_bytes(*length))..)?;
        }
        if PARAMETER_SETS.contains(&(kind & 0x3f)) {
            arrays.extend(&whole[..whole.len() - units.len()]);
            kept += 1;
        }
        rest = units;
    }
    rest.is_empty().then(|| [head, &[kept], &arrays].concat())
}

fn unexpected(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::{CONFIGURATION, SAMPLE_ENTRY, SAMPLE_LIST, find, keep_parameter_sets};

    fn boxed(kind: &str, content: &[u8]) -> Vec<u8> {
        let size = u32::try_from(content.len() + 8).expect("small");
        [&size.to_be_bytes(), kind.as_bytes(), content].concat()
    }

    fn array(kind: u8, units: &[&[u8]]) -> Vec<u8> {
        let count = u16::try_from(units.len()).expect("few").to_be_bytes();
        let units =
            units.iter().flat_map(|unit| [&u16::try_from(unit.len()).expect("short").to_be_bytes(), *unit].concat());
        [0x80 | kind, count[0], count[1]].into_iter().chain(units).collect()
    }

    fn configuration(arrays: &[Vec<u8>]) -> Vec<u8> {
        [&[7; CONFIGURATION][..], &[u8::try_from(arrays.len()).expect("few")], &arrays.concat()].concat()
    }

    /// A video with a sound before it and its data on both sides of the index.
    fn video(configuration: &[u8]) -> Vec<u8> {
        let track = |sample: Vec<u8>| {
            let list = boxed("stsd", &[&[0; SAMPLE_LIST][..], &sample].concat());
            boxed("trak", &boxed("mdia", &boxed("minf", &boxed("stbl", &list))))
        };
        let entry = [&[0; SAMPLE_ENTRY][..], &boxed("hvcC", configuration), &boxed("colr", b"colours")].concat();
        let index = [boxed("mvhd", &[0; 100]), track(boxed("mp4a", &[0; 90])), track(boxed("hvc1", &entry))];
        [boxed("ftyp", b"isom"), boxed("moov", &index.concat()), boxed("mdat", b"pictures")].concat()
    }

    #[test]
    fn messages_of_the_camera_go_and_everything_else_keeps_its_place() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("video.mp4");
        let sets = [array(32, &[b"video"]), array(33, &[b"sequence", b"another"]), array(34, &[b"picture"])];
        let place = [array(39, &[b"47.4999 N", b"8.7245 E"]), array(40, &[b"Winterthur"])];
        let before = video(&configuration(&[&sets[..1], &place[..1], &sets[1..], &place[1..]].concat()));
        std::fs::write(&path, &before).expect("written");

        keep_parameter_sets(&path).expect("done");

        let after = std::fs::read(&path).expect("readable");
        assert_eq!(after.len(), before.len());
        assert!(after.ends_with(b"pictures"));
        for secret in [b"47.4999".as_slice(), b"8.7245", b"Winterthur"] {
            assert!(!after.windows(secret.len()).any(|window| window == secret));
        }
        let index = &after[12 + 8..];
        assert_eq!(index[find(index).expect("a configuration")], configuration(&sets));
        assert!(after.windows(15).any(|window| window == boxed("colr", b"colours")), "what follows is still there");

        std::fs::write(&path, video(&configuration(&sets))).expect("written");
        keep_parameter_sets(&path).expect("nothing to do");
        assert_eq!(std::fs::read(&path).expect("readable"), video(&configuration(&sets)));
    }

    #[test]
    fn a_file_that_is_built_otherwise_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("video.mp4");
        let whole = video(&configuration(&[array(32, &[b"video"])]));
        let mut open = video(&configuration(&[array(39, &[b"place of it"])]));
        let at = open.windows(5).position(|window| window == b"place").expect("there") - 1;
        open[at] = 200;
        for odd in [Vec::new(), b"short".to_vec(), whole[..60].to_vec(), boxed("moov", b"empty"), open] {
            std::fs::write(&path, &odd).expect("written");
            assert!(keep_parameter_sets(&path).is_err(), "{odd:?}");
        }
    }
}
