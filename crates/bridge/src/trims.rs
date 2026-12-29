use elea_library::{Error, Result, TrimAction, TrimHistoryEntry, TrimStatus, Trimming, VideoExtent, VideoTrim};

use crate::{error_kind, ffi, named};

pub fn trimming(trimming: &Trimming) -> ffi::Trimming {
    let whole_ms = trimming.whole_ms.unwrap_or_default();
    let (state, part, delay_ms) = match trimming.part {
        None => (ffi::TrimState::None, None, 0),
        Some((part, TrimStatus::Pending)) => (ffi::TrimState::Pending, Some(part), 0),
        Some((part, TrimStatus::Ready { delay_ms })) => (ffi::TrimState::Ready, Some(part), delay_ms),
        Some((part, TrimStatus::Failed)) => (ffi::TrimState::Failed, Some(part), 0),
    };
    let (start_ms, end_ms) = range(part);
    ffi::Trimming { whole_ms, state, start_ms, end_ms, delay_ms }
}

pub fn extent(extent: VideoExtent) -> ffi::VideoExtent {
    let (start_ms, end_ms) = range(extent.part);
    ffi::VideoExtent { start_ms, end_ms, made: extent.made.unwrap_or_default(), is_whole: extent.is_whole }
}

pub fn asked(extent: &ffi::VideoExtent) -> VideoExtent {
    let ffi::VideoExtent { start_ms, end_ms, ref made, is_whole } = *extent;
    VideoExtent {
        part: (end_ms > 0).then_some(VideoTrim { start_ms, end_ms }),
        made: named(made).map(str::to_owned),
        is_whole,
    }
}

pub fn history(entries: Result<Vec<TrimHistoryEntry>>) -> ffi::TrimHistory {
    match entries.map(|entries| entries.into_iter().map(version).collect()) {
        Ok(versions) => ffi::TrimHistory { error: ffi::ErrorKind::None, message: String::new(), versions },
        Err(error) => ffi::TrimHistory {
            error: error_kind(error.kind()),
            message: Error::to_string(&error),
            versions: Vec::new(),
        },
    }
}

fn version(entry: TrimHistoryEntry) -> ffi::TrimVersion {
    let (start_ms, end_ms) = range(entry.trim);
    ffi::TrimVersion {
        id: entry.id,
        step: match entry.action {
            TrimAction::Trimmed => ffi::TrimStep::Trimmed,
            TrimAction::Reset => ffi::TrimStep::Reset,
            TrimAction::Undone => ffi::TrimStep::Undone,
            TrimAction::TakenOver => ffi::TrimStep::TakenOver,
        },
        author: entry.author.map(|author| author.name).unwrap_or_default(),
        created_at: entry.created_at.unix_timestamp(),
        start_ms,
        end_ms,
        is_undone: entry.undone,
    }
}

/// From where to where; the other side has no optional parts, one that ends at 0 stands for none.
fn range(part: Option<VideoTrim>) -> (u64, u64) {
    part.map_or((0, 0), |VideoTrim { start_ms, end_ms }| (start_ms, end_ms))
}
