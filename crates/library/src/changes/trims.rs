//! Which part of a video shows. The server keeps the last one, so each change notes what shows then.

use elea_protocol::{AssetSelection, Command, VideoTrim, VideoTrimChange, VideoTrimUndo};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::store::show_trim;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "trim", rename_all = "snake_case")]
pub(crate) enum TrimChange {
    Show {
        video: TrimmedVideo,
    },
    /// Takes back what was sent as `command`. Without a video nothing changes here, as it was trimmed again since.
    Undo {
        command: Uuid,
        video: Option<TrimmedVideo>,
    },
}

/// What a video shows after a change; all of it without a part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TrimmedVideo {
    pub id: String,
    pub part: Option<VideoTrim>,
}

/// What a trim did, to be undone while nothing trimmed the video again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TrimUndo {
    pub command: Uuid,
    pub id: String,
    pub before: Option<VideoTrim>,
    pub after: Option<VideoTrim>,
}

impl TrimChange {
    /// `None` for a video that is on no Elea server.
    pub(super) fn command(&self) -> Option<Command> {
        Some(match self {
            Self::Show { video: TrimmedVideo { id, part } } => {
                let asset_id = Uuid::parse_str(id).ok()?;
                match *part {
                    Some(trim) => Command::SetVideoTrim(VideoTrimChange { asset_id, trim }),
                    None => Command::ResetVideoTrim(AssetSelection { asset_ids: vec![asset_id] }),
                }
            }
            Self::Undo { command, .. } => Command::UndoVideoTrim(VideoTrimUndo { command_id: *command }),
        })
    }

    pub(super) fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        match self {
            Self::Show { video } | Self::Undo { video: Some(video), .. } => show_trim(transaction, video),
            Self::Undo { video: None, .. } => Ok(()),
        }
    }
}
