//! Showing only a part of a video. Elea only. The part is a setting that is queued like any other change; the file
//! stays as it is.

use std::path::{Path, PathBuf};

use elea_protocol::{TrimHistoryEntry, VideoTrim};
use reqwest::Response;
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use uuid::Uuid;

use crate::backend::{Backend, Download, elea_id};
use crate::changes::TrimUndo;
use crate::edits::Edited;
use crate::elea::code;
use crate::export::ExportControl;
use crate::store::{Trimming, VideoExtent};
use crate::{Error, Inner, Library, Result, elea, export, lock};

impl Library {
    /// Whether the server trims videos, as far as it has said.
    #[must_use]
    pub fn trims_videos(&self) -> bool {
        self.account().is_some_and(|account| account.trims_videos())
    }

    pub fn trimming(&self, key: i64) -> Result<Trimming> {
        self.inner.store.trimming(key)?.ok_or(Error::UnknownAsset)
    }

    /// Shows only this part of a video, measured on all of it, in the place of any before.
    pub fn trim(&self, key: i64, part: VideoTrim) -> Result<Edited> {
        if !self.trims_videos() {
            return Err(Error::Unsupported);
        }
        let undo = self.keep_decision(|| self.inner.store.enqueue_trim(key, part))?;
        let Some(undo) = undo else { return Ok(Edited::default()) };
        let count = usize::from(undo.before != undo.after);
        let undo =
            serde_json::to_string(&undo).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        Ok(Edited { count, undo })
    }

    /// Shows all of a video again. Nothing changes when it does already.
    pub fn untrim(&self, key: i64) -> Result<Edited> {
        let Trimming { whole_ms, part, .. } = self.trimming(key)?;
        let Some((whole_ms, _)) = whole_ms.zip(part) else { return Ok(Edited::default()) };
        self.trim(key, VideoTrim { start_ms: 0, end_ms: whole_ms })
    }

    /// Takes back what [`Library::trim`] did, by the [`Edited::undo`] it returned.
    pub fn undo_trim(&self, undo: &str) -> Result<()> {
        // Made by this library a moment ago, so one it cannot read is none.
        let undo: TrimUndo = serde_json::from_str(undo).map_err(|_| Error::Unsupported)?;
        self.keep_decision(|| self.inner.store.undo_trim(undo))
    }

    /// Every trim a video ever had, the oldest first. Blocks; call it from a worker thread.
    pub fn trim_history(&self, key: i64) -> Result<Vec<TrimHistoryEntry>> {
        let id = elea_id(&self.asset_id(key)?)?;
        let Backend::Elea(client) = self.backend()? else { return Err(Error::Unsupported) };
        self.inner.noting(&client, self.inner.runtime.block_on(client.trims(id)))
    }

    /// What a player gets of a video, and what of that it is to show. What the user sees through an album alone or
    /// hides comes from the server as it is to be shown.
    pub fn video_extent(&self, key: i64) -> Result<VideoExtent> {
        if self.hidden_asset(key).is_some() || self.inner.store.seen_asset(key)?.is_some() {
            return Ok(VideoExtent::default());
        }
        self.inner.store.video_extent(key)
    }
}

impl Inner {
    /// Waits until the server knows which part of a video shows.
    pub(crate) async fn trim_sent(&self, key: i64, control: &ExportControl) -> Result<()> {
        while self.store.trimming(key)?.ok_or(Error::UnknownAsset)?.is_queued {
            if let Some((reason, _)) = lock(&self.held_up).clone() {
                return Err(Error::HeldUp(reason));
            }
            control.wait().await?;
        }
        control.goes_on();
        Ok(())
    }
}

/// Saves the part that a trimmed video shows, once the server has made it, under a name made from that of the whole.
/// `None` when all of it is shown by now.
pub(crate) async fn export_part(
    client: &elea::Client,
    asset: Uuid,
    whole: &str,
    directory: &Path,
    control: &ExportControl,
) -> Result<Option<PathBuf>> {
    let response = match once_made(control, || client.trimmed(asset)).await {
        Ok(response) => response,
        Err(Error::Elea(error)) if error.code() == Some(code::NOT_TRIMMED) => return Ok(None),
        Err(error) => return Err(error),
    };
    let extension = match response.headers().get(CONTENT_TYPE).and_then(|kind| kind.to_str().ok()) {
        Some("video/quicktime") => "mov",
        Some("video/mp4") => "mp4",
        _ => return Err(elea::Error::Malformed("no part of a video".to_owned()).into()),
    };
    let stem = whole.rsplit_once('.').map_or(whole, |(stem, _)| stem);
    let name = format!("{stem}-trimmed.{extension}");
    export::save(directory, &name, async { Ok(Download::Elea(response)) }).await.map(Some)
}

/// Asks the server for a file until it has made the part of a trimmed video that this is.
pub(crate) async fn once_made<F>(control: &ExportControl, ask: impl Fn() -> F) -> Result<Response>
where
    F: Future<Output = std::result::Result<Response, elea::Error>>,
{
    loop {
        match ask().await {
            Err(error) if error.code() == Some(code::NOT_READY) => control.wait().await?,
            answer => {
                control.goes_on();
                return Ok(answer?);
            }
        }
    }
}

/// Saves a download under the name the server gives it, or `fallback` if that is none.
pub(crate) async fn save_attachment(response: Response, directory: &Path, fallback: &str) -> Result<PathBuf> {
    // What a hotel's sign-in page answers is not the file.
    let Some(name) = response.headers().get(CONTENT_DISPOSITION).and_then(export::attachment_name) else {
        return Err(elea::Error::Malformed("no file for a download".to_owned()).into());
    };
    export::save(directory, &export::file_name(&name, fallback), async { Ok(Download::Elea(response)) }).await
}
