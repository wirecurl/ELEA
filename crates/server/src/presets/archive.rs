//! A ZIP file full of presets. The names of the files in it are only ever shown; nothing is written anywhere.

use std::borrow::Cow;
use std::io::{Cursor, Read};

use elea_protocol::PresetFailureReason;
use zip::ZipArchive;

use super::{Contents, base, extension, folder, read_one, stem, title};

/// The most entries, folders included.
const MAX_ENTRIES: usize = 10_000;
/// The most bytes of all files that are unpacked.
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;

pub fn read(file: &str, bytes: &[u8], language: Option<&str>) -> Contents {
    let mut contents = Contents::default();
    let mut archive = match ZipArchive::new(Cursor::new(bytes)) {
        Ok(archive) if archive.len() <= MAX_ENTRIES => archive,
        Ok(_) => {
            contents.add(file, Err(PresetFailureReason::TooLarge.into()));
            return contents;
        }
        Err(_) => {
            contents.add(file, Err(PresetFailureReason::Damaged.into()));
            return contents;
        }
    };
    let mut left = MAX_UNPACKED;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(index) else {
            contents.add(file, Err(PresetFailureReason::Damaged.into()));
            continue;
        };
        let path =
            entry.name().map_or_else(|_| String::from_utf8_lossy(entry.name_raw()).into_owned(), Cow::into_owned);
        let encrypted = entry.encrypted();
        if entry.is_dir() || is_hidden(&path) {
            continue;
        }
        drop(entry);
        let Some(limit) = super::limit(&extension(&path)) else {
            if super::is_archive(&path) {
                contents.add(&path, Err(PresetFailureReason::Archive.into()));
            } else {
                contents.ignored += 1;
            }
            continue;
        };
        if encrypted {
            contents.add(&path, Err(PresetFailureReason::Encrypted.into()));
            continue;
        }
        let limit = u64::try_from(limit).unwrap_or(u64::MAX).min(left);
        let mut unpacked = Vec::new();
        // What the archive says of the size is not to be trusted.
        let read = archive.by_index(index).map(|entry| entry.take(limit + 1).read_to_end(&mut unpacked));
        let length = u64::try_from(unpacked.len()).unwrap_or(u64::MAX);
        left = left.saturating_sub(length);
        contents.add(
            &path,
            match read {
                Ok(Ok(_)) if length <= limit => read_one(&path, &unpacked, language).map(|mut found| {
                    let group = folder(&path).and_then(title).or_else(|| title(stem(file)));
                    found.group = found.group.or(group);
                    found
                }),
                Ok(Ok(_)) => Err(PresetFailureReason::TooLarge.into()),
                _ => Err(PresetFailureReason::Damaged.into()),
            },
        );
    }
    contents
}

/// What systems leave in archives without being asked.
fn is_hidden(path: &str) -> bool {
    base(path).starts_with('.') || path.split(['/', '\\']).any(|part| part == "__MACOSX")
}
