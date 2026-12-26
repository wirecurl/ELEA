use elea_library::{CollectionProgress, Error, PhotoContent, Recognised, Recognition, RecognitionState, Result};

use crate::{error_kind, ffi};

pub fn known(content: ffi::PhotoContent) -> Result<PhotoContent> {
    match content {
        ffi::PhotoContent::Document => Ok(PhotoContent::Document),
        ffi::PhotoContent::Receipt => Ok(PhotoContent::Receipt),
        ffi::PhotoContent::Handwriting => Ok(PhotoContent::Handwriting),
        ffi::PhotoContent::Illustration => Ok(PhotoContent::Illustration),
        _ => Err(Error::Unsupported),
    }
}

pub fn shown(contents: Option<Vec<PhotoContent>>) -> ffi::PhotoContents {
    let known = contents.is_some();
    let content = |content| match content {
        PhotoContent::Document => ffi::PhotoContent::Document,
        PhotoContent::Receipt => ffi::PhotoContent::Receipt,
        PhotoContent::Handwriting => ffi::PhotoContent::Handwriting,
        PhotoContent::Illustration => ffi::PhotoContent::Illustration,
    };
    ffi::PhotoContents { known, all: contents.unwrap_or_default().into_iter().map(content).collect() }
}

pub fn corrected(corrected: Result<Recognised>) -> ffi::PhotosEdited {
    let (error, message, corrected) = match corrected {
        Ok(corrected) => (ffi::ErrorKind::None, String::new(), corrected),
        Err(error) => (error_kind(error.kind()), error.to_string(), Recognised::default()),
    };
    let count = u32::try_from(corrected.count).unwrap_or(u32::MAX);
    ffi::PhotosEdited { error, message, count, undo: corrected.undo }
}

pub fn progress(progress: Result<Option<CollectionProgress>>) -> ffi::CollectionProgress {
    let (error, message, progress) = match progress {
        Ok(progress) => (ffi::ErrorKind::None, String::new(), progress),
        Err(error) => (error_kind(error.kind()), error.to_string(), None),
    };
    ffi::CollectionProgress {
        error,
        message,
        recognises: progress.is_some(),
        contents: recognition(progress.map(|progress| progress.contents)),
        qr_codes: recognition(progress.map(|progress| progress.qr_codes)),
    }
}

fn recognition(recognition: Option<Recognition>) -> ffi::Recognition {
    let Some(Recognition { state, photos }) = recognition else {
        return ffi::Recognition { state: ffi::RecognitionState::Complete, read: 0, total: 0 };
    };
    let state = match state {
        RecognitionState::Off => ffi::RecognitionState::Off,
        RecognitionState::ModelMissing => ffi::RecognitionState::ModelMissing,
        RecognitionState::Unavailable => ffi::RecognitionState::Unavailable,
        RecognitionState::Working => ffi::RecognitionState::Working,
        RecognitionState::Complete => ffi::RecognitionState::Complete,
    };
    ffi::Recognition { state, read: photos.read, total: photos.total }
}
