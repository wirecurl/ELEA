//! The part of a video that is shown. The file stays as it is.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{EditAuthor, EditState};

/// The least that may be left of a video, in milliseconds.
pub const MIN_TRIMMED_MS: u64 = 1000;

/// From where to where a video is shown, in milliseconds from its beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoTrim {
    pub start_ms: u64,
    pub end_ms: u64,
}

impl VideoTrim {
    /// Whether it leaves at least a second of a video of this length, or all of a shorter one.
    #[must_use]
    pub fn is_valid(&self, duration_ms: u64) -> bool {
        self.end_ms <= duration_ms
            && self.end_ms.checked_sub(self.start_ms).is_some_and(|left| left >= MIN_TRIMMED_MS.min(duration_ms).max(1))
    }

    /// Whether it leaves the whole of a video of this length.
    #[must_use]
    pub fn is_whole(&self, duration_ms: u64) -> bool {
        self.start_ms == 0 && self.end_ms >= duration_ms
    }
}

/// How a video is trimmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetTrim {
    pub start_ms: u64,
    pub end_ms: u64,
    /// While it is not `ready`, whoever may see the whole video plays the part of that.
    pub state: EditState,
    /// Names the video that holds the part alone, once the server made it. Another trim gets another id.
    pub rendering_id: Option<Uuid>,
    /// How much later than chosen a download begins, which copies the recording from the next key frame on. Missing until
    /// the video is ready, and when a download begins where it was chosen.
    pub download_delay_ms: Option<u64>,
}

/// Set the part of a video that is shown, instead of any before. It is measured on the whole video.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoTrimChange {
    pub asset_id: Uuid,
    pub trim: VideoTrim,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VideoTrimUndo {
    /// The command that trimmed the video or showed all of it again.
    pub command_id: Uuid,
}

/// How a video was trimmed over time, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrimHistory {
    pub entries: Vec<TrimHistoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrimHistoryEntry {
    pub id: i64,
    pub action: TrimAction,
    /// Missing when nobody knows any more.
    pub author: Option<EditAuthor>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// What was shown from then on; missing when that was the whole video.
    pub trim: Option<VideoTrim>,
    /// Whether it was undone since.
    pub undone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum TrimAction {
    Trimmed,
    /// The whole video is shown again.
    Reset,
    /// The trim before was undone.
    Undone,
    /// It came from a duplicate that was merged into the video.
    TakenOver,
}

#[cfg(test)]
mod tests {
    use super::VideoTrim;

    #[test]
    fn a_trim_leaves_a_second_or_all_of_a_shorter_video() {
        let is_valid = |start_ms, end_ms, duration| VideoTrim { start_ms, end_ms }.is_valid(duration);
        assert!(is_valid(0, 10_000, 10_000));
        assert!(is_valid(9_000, 10_000, 10_000));
        assert!(!is_valid(9_001, 10_000, 10_000), "less than a second");
        assert!(!is_valid(0, 10_001, 10_000), "it ends after the video");
        assert!(!is_valid(5_000, 5_000, 10_000));
        assert!(!is_valid(6_000, 5_000, 10_000), "it ends before it starts");
        assert!(!is_valid(0, u64::MAX, 10_000));
        assert!(!is_valid(u64::MAX, 0, 10_000));
        assert!(is_valid(0, 700, 700));
        assert!(!is_valid(1, 700, 700));
        assert!(!is_valid(0, 0, 0));
        assert!(VideoTrim { start_ms: 0, end_ms: 700 }.is_whole(700));
        assert!(!VideoTrim { start_ms: 0, end_ms: 699 }.is_whole(700));
        assert!(!VideoTrim { start_ms: 1, end_ms: 700 }.is_whole(700));
    }
}
