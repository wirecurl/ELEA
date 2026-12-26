use elea_library::{CollectionProgress, Recognition, RecognitionState, Result};

use crate::{error_kind, ffi};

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
