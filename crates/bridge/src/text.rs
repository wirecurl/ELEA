use elea_library::{FoundIn, FoundRow, PictureSearch};

use crate::ffi;

pub fn found(key: i64, rows: Vec<FoundRow>) -> ffi::FoundText {
    let row = |row: FoundRow| ffi::FoundRow {
        source: match row.source {
            FoundIn::Caption => ffi::FoundIn::Caption,
            FoundIn::FileName => ffi::FoundIn::FileName,
            FoundIn::Photo => ffi::FoundIn::Photo,
            FoundIn::Camera => ffi::FoundIn::Camera,
        },
        parts: row.parts.into_iter().map(|part| ffi::FoundPart { text: part.text, found: part.found }).collect(),
    };
    ffi::FoundText { key, rows: rows.into_iter().map(row).collect() }
}

pub fn pictures(pictures: PictureSearch) -> ffi::PictureSearch {
    match pictures {
        PictureSearch::Searched => ffi::PictureSearch::Searched,
        PictureSearch::Disabled => ffi::PictureSearch::Disabled,
        PictureSearch::NotReady => ffi::PictureSearch::NotReady,
        PictureSearch::Unavailable => ffi::PictureSearch::Unavailable,
    }
}
