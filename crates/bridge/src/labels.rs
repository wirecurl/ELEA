//! The stars and keywords of several photos between the library and the app.

use elea_library::{LabelChange, LabelShares, LabelsChanged, LabelsRestored, Result};

use crate::{error_kind, ffi};

pub fn shares(shares: LabelShares) -> ffi::LabelShares {
    let LabelShares { assets, stars, keywords } = shares;
    ffi::LabelShares {
        photos: number(assets),
        stars: stars
            .into_iter()
            .map(|(stars, count)| ffi::StarsShare { stars: stars.unwrap_or_default(), count: number(count) })
            .collect(),
        keywords: keywords.into_iter().map(|(name, count)| ffi::KeywordShare { name, count: number(count) }).collect(),
    }
}

pub fn change(change: &ffi::LabelChange) -> LabelChange {
    LabelChange { stars: change.rates.then_some(change.stars), add: change.add.clone(), remove: change.remove.clone() }
}

pub fn changed(changed: Result<LabelsChanged>) -> ffi::PhotosEdited {
    let (error, message, changed) = match changed {
        Ok(changed) => (ffi::ErrorKind::None, String::new(), changed),
        Err(error) => (error_kind(error.kind()), error.to_string(), LabelsChanged::default()),
    };
    ffi::PhotosEdited { error, message, count: number(changed.count), undo: changed.undo }
}

pub fn restored(restored: Result<LabelsRestored>) -> ffi::LabelsRestored {
    let (error, message, restored) = match restored {
        Ok(restored) => (ffi::ErrorKind::None, String::new(), restored),
        Err(error) => (error_kind(error.kind()), error.to_string(), LabelsRestored::default()),
    };
    ffi::LabelsRestored { error, message, back: number(restored.back), kept: number(restored.kept) }
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
