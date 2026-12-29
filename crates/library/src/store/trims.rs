//! The parts that trimmed videos show.

use elea_protocol::{AssetSummary, VideoTrim};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use super::mirror::state_name;
use super::{Store, insert_change, lock};
use crate::changes::{Change, Json, TrimChange, TrimUndo, TrimmedVideo, read_trim};
use crate::error::{Error, Result};

/// How far the server is with the video of the part alone, which is all that others get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimStatus {
    /// Also while the server has yet to hear of the part.
    Pending,
    /// `delay_ms` is how much later than chosen its file begins.
    Ready { delay_ms: u64 },
    /// Saving the part again has the server try once more.
    Failed,
}

/// What a video shows of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trimming {
    /// How long all of it is; `None` while the server has not said.
    pub whole_ms: Option<u64>,
    /// `None` for all of it.
    pub part: Option<(VideoTrim, TrimStatus)>,
    /// Whether that is on its way to the server.
    pub is_queued: bool,
}

/// What a player gets of a video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VideoExtent {
    /// The part that shows; `None` for all the server gives.
    pub part: Option<VideoTrim>,
    /// Names the video of the part alone, once there is one. Without it, a player gets the whole and keeps to that.
    pub made: Option<String>,
    /// All of the video is asked for, although the server may know a part.
    pub is_whole: bool,
}

impl VideoExtent {
    /// All of a video on a server that trims them, whatever it shows.
    #[must_use]
    pub fn whole() -> Self {
        Self { is_whole: true, ..Self::default() }
    }

    pub(crate) fn query(&self) -> Option<(&'static str, &str)> {
        match &self.made {
            Some(made) => Some(("trim", made)),
            None => self.is_whole.then_some(("whole", "true")),
        }
    }
}

struct TrimRow {
    id: String,
    is_video: bool,
    is_trashed: bool,
    trimming: Trimming,
    made: Option<String>,
}

fn read(connection: &Connection, key: i64) -> rusqlite::Result<Option<TrimRow>> {
    connection
        .prepare_cached(
            "SELECT id, is_video, is_trashed, whole_ms, trim, is_trimmed_here, trim_state, trim_id, trim_delay_ms
             FROM assets WHERE key = ?1",
        )?
        .query_row([key], |row| {
            let millis = |column| Ok::<_, rusqlite::Error>(row.get::<_, Option<i64>>(column)?.map(i64::unsigned_abs));
            let is_queued: bool = row.get(5)?;
            let state: Option<String> = row.get(6)?;
            let status = match state.as_deref().filter(|_| !is_queued) {
                Some("ready") => TrimStatus::Ready { delay_ms: millis(8)?.unwrap_or(0) },
                Some("failed") => TrimStatus::Failed,
                _ => TrimStatus::Pending,
            };
            let part = read_trim(row, 4)?.map(|part| (part, status));
            Ok(TrimRow {
                id: row.get(0)?,
                is_video: row.get(1)?,
                is_trashed: row.get(2)?,
                trimming: Trimming { whole_ms: millis(3)?, part, is_queued },
                made: row.get(7)?,
            })
        })
        .optional()
}

impl Store {
    /// `None` for an asset the store does not know.
    pub fn trimming(&self, key: i64) -> Result<Option<Trimming>> {
        Ok(read(&lock(&self.reader), key)?.map(|video| video.trimming))
    }

    /// What to play of a video.
    pub fn video_extent(&self, key: i64) -> Result<VideoExtent> {
        let Some(TrimRow { trimming, made, .. }) = read(&lock(&self.reader), key)? else {
            return Ok(VideoExtent::default());
        };
        let part = trimming.part.map(|(part, _)| part);
        let made = made.filter(|_| part.is_some() && !trimming.is_queued);
        let is_whole = made.is_none() && (part.is_some() || trimming.is_queued);
        Ok(VideoExtent { part, made, is_whole })
    }

    /// Shows only this part of a video, in the place of any before, and queues that. Returns how to undo it, unless the
    /// video shows the part already. One the server could not make is sent once more.
    pub fn enqueue_trim(&self, key: i64, part: VideoTrim) -> Result<Option<TrimUndo>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let video = read(&transaction, key)?.ok_or(Error::UnknownAsset)?;
        if !video.is_video {
            return Err(Error::NotAVideo);
        }
        if video.is_trashed {
            return Err(Error::Trashed);
        }
        let whole = video.trimming.whole_ms.filter(|&whole| part.is_valid(whole)).ok_or(Error::InvalidTrim)?;
        let after = (!part.is_whole(whole)).then_some(part);
        let (before, status) = video.trimming.part.unzip();
        if after == before && status != Some(TrimStatus::Failed) {
            return Ok(None);
        }
        let command = Uuid::now_v7();
        let change = TrimChange::Show { video: TrimmedVideo { id: video.id.clone(), part: after } };
        insert_change(&transaction, &Change::Trim(change), Some(command))?;
        transaction.commit()?;
        Ok(Some(TrimUndo { command, id: video.id, before, after }))
    }

    /// Takes back what a trim did, except to a video trimmed again since.
    pub fn undo_trim(&self, TrimUndo { command, id, before, after }: TrimUndo) -> Result<()> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let shown = transaction
            .prepare_cached("SELECT trim FROM assets WHERE id = ?1")?
            .query_row([&id], |row| read_trim(row, 0))
            .optional()?;
        let video = (shown == Some(after)).then_some(TrimmedVideo { id, part: before });
        insert_change(&transaction, &Change::Trim(TrimChange::Undo { command, video }), None)?;
        transaction.commit()?;
        Ok(())
    }
}

/// Notes what the server says of a video that is `whole_ms` long, or of a photo.
pub(super) fn put_trim(
    transaction: &Transaction<'_>,
    id: &str,
    asset: &AssetSummary,
    whole_ms: Option<u64>,
) -> rusqlite::Result<()> {
    let millis = |ms: u64| i64::try_from(ms).ok();
    let trim = asset.trim.as_ref();
    transaction
        .prepare_cached(
            "UPDATE assets SET whole_ms = ?2, trim = ?3, server_trim = ?3, trim_state = ?4, trim_id = ?5,
                trim_delay_ms = ?6, is_trimmed_here = 0
             WHERE id = ?1",
        )?
        .execute(params![
            id,
            whole_ms.and_then(millis),
            trim.map(|trim| Json(VideoTrim { start_ms: trim.start_ms, end_ms: trim.end_ms })),
            trim.map(|trim| state_name(trim.state)),
            trim.and_then(|trim| trim.rendering_id).map(|made| made.to_string()),
            trim.and_then(|trim| trim.download_delay_ms).and_then(millis),
        ])
        .map(drop)
}

/// Shows this part of a video from now on, until the server is said to have another.
pub(crate) fn show_trim(
    transaction: &Transaction<'_>,
    TrimmedVideo { id, part }: &TrimmedVideo,
) -> rusqlite::Result<()> {
    transaction
        .prepare_cached(
            "UPDATE assets SET trim = ?2, is_trimmed_here = 1,
                duration_ms = IFNULL(?2 ->> '$.endMs' - ?2 ->> '$.startMs', whole_ms)
             WHERE id = ?1",
        )?
        .execute(params![id, part.map(Json)])
        .map(drop)
}

/// Shows videos as the server has them; the queued changes must be applied again after it.
pub(super) fn show_as_on_the_server(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction
        .prepare_cached(
            "UPDATE assets SET trim = server_trim, is_trimmed_here = 0,
                duration_ms = IFNULL(server_trim ->> '$.endMs' - server_trim ->> '$.startMs', whole_ms)
             WHERE is_trimmed_here = 1",
        )?
        .execute([])
        .map(drop)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::model::{LibraryFilter, Scope};
    use crate::store::mirror::tests::Household;

    const PART: VideoTrim = VideoTrim { start_ms: 2_000, end_ms: 6_500 };
    const OTHER: VideoTrim = VideoTrim { start_ms: 0, end_ms: 3_000 };
    const ALL: VideoTrim = VideoTrim { start_ms: 0, end_ms: 10_000 };

    struct Clip {
        home: Household,
        asset: Value,
        key: i64,
    }

    impl Clip {
        /// A video of ten seconds.
        fn new() -> Self {
            let home = Household::new();
            let mut asset = home.asset(Uuid::now_v7(), false, home.anna);
            Household::set_file(&mut asset, "clip");
            asset["resources"][0]["role"] = json!("video");
            asset["resources"][0]["durationMs"] = json!(10_000);
            (asset["kind"], asset["durationMs"]) = (json!("video"), json!(10_000));
            home.sync(&json!({ "assets": [asset] }));
            let key = home.key(Uuid::parse_str(asset["id"].as_str().expect("an id")).expect("an id"));
            Self { home, asset, key }
        }

        /// The server says which part it has and how far it is with that.
        fn sync(&self, part: Option<VideoTrim>, state: &str, made: Option<Uuid>) {
            let mut asset = self.asset.clone();
            if let Some(VideoTrim { start_ms, end_ms }) = part {
                asset["durationMs"] = json!(end_ms - start_ms);
                asset["trim"] = json!({
                    "startMs": start_ms, "endMs": end_ms, "state": state, "renderingId": made,
                    "downloadDelayMs": made.map(|_| 400),
                });
            }
            self.home.sync(&json!({ "assets": [asset] }));
        }

        fn trim(&self, part: VideoTrim) -> Option<TrimUndo> {
            self.home.store.enqueue_trim(self.key, part).expect("trim")
        }

        fn trimming(&self) -> Trimming {
            self.home.store.trimming(self.key).expect("trimming").expect("the video")
        }

        /// The part, how far the server is with it, and how long the timeline says the video is.
        fn shown(&self) -> (Option<(VideoTrim, TrimStatus)>, u32) {
            let rows = self.home.store.timeline(&Scope::Library, LibraryFilter::All, 0).expect("timeline");
            (self.trimming().part, rows[0].duration_ms)
        }

        fn extent(&self) -> VideoExtent {
            self.home.store.video_extent(self.key).expect("extent")
        }

        fn queued(&self) -> usize {
            usize::try_from(self.home.store.pending_changes().expect("queue")).expect("few")
        }
    }

    fn pending(part: VideoTrim) -> (VideoTrim, TrimStatus) {
        (part, TrimStatus::Pending)
    }

    #[test]
    fn a_trim_shows_at_once_and_the_part_alone_plays_once_the_server_has_made_it() {
        let clip = Clip::new();
        assert_eq!((clip.shown(), clip.extent()), ((None, 10_000), VideoExtent::default()));

        clip.trim(PART).expect("something changed");
        assert_eq!(clip.shown(), (Some(pending(PART)), 4_500));
        let whole = VideoExtent { part: Some(PART), made: None, is_whole: true };
        assert_eq!((clip.extent(), clip.trimming().is_queued), (whole.clone(), true));

        clip.home.send();
        clip.sync(Some(PART), "pending", None);
        assert_eq!((clip.shown(), clip.extent()), ((Some(pending(PART)), 4_500), whole));
        assert_eq!((clip.trimming().is_queued, clip.trimming().whole_ms), (false, Some(10_000)));

        let made = Uuid::now_v7();
        clip.sync(Some(PART), "ready", Some(made));
        assert_eq!(clip.shown(), (Some((PART, TrimStatus::Ready { delay_ms: 400 })), 4_500));
        let extent = VideoExtent { part: Some(PART), made: Some(made.to_string()), is_whole: false };
        assert_eq!(clip.extent(), extent);
        assert_eq!(extent.query(), Some(("trim", made.to_string().as_str())));

        // Of the next part there is nothing yet, whatever there is of the one before.
        clip.trim(OTHER).expect("something changed");
        assert_eq!(clip.extent(), VideoExtent { part: Some(OTHER), made: None, is_whole: true });
        clip.home.refuse();
        assert_eq!((clip.shown().1, clip.extent()), (4_500, extent), "refused, it is what it was");
    }

    #[test]
    fn all_of_a_video_is_no_part_of_it() {
        let clip = Clip::new();
        assert_eq!((clip.trim(ALL), clip.queued()), (None, 0));
        clip.sync(Some(PART), "ready", Some(Uuid::now_v7()));
        clip.trim(ALL).expect("something changed");
        assert_eq!(clip.shown(), (None, 10_000));
        let all = VideoExtent { part: None, made: None, is_whole: true };
        assert_eq!(clip.extent(), all, "the server still knows the part");
        assert_eq!(all, VideoExtent::whole());
    }

    #[test]
    fn only_a_part_the_server_could_not_make_is_worth_saving_again() {
        let clip = Clip::new();
        clip.sync(Some(PART), "ready", Some(Uuid::now_v7()));
        assert_eq!((clip.trim(PART), clip.queued()), (None, 0));
        clip.sync(Some(PART), "failed", None);
        assert_eq!(clip.shown().0, Some((PART, TrimStatus::Failed)));
        let undo = clip.trim(PART).expect("sent again");
        assert_eq!((undo.before == undo.after, clip.queued(), clip.shown().0), (true, 1, Some(pending(PART))));
    }

    #[test]
    fn refuses_what_cannot_be_trimmed() {
        let clip = Clip::new();
        let store = &clip.home.store;
        for (start_ms, end_ms) in [(0, 10_001), (4_000, 4_999), (5_000, 4_000)] {
            let refused = store.enqueue_trim(clip.key, VideoTrim { start_ms, end_ms });
            assert!(matches!(refused, Err(Error::InvalidTrim)), "{start_ms} {end_ms}");
        }
        let (_, photo) = clip.home.add(false, clip.home.anna);
        assert!(matches!(store.enqueue_trim(photo, PART), Err(Error::NotAVideo)));
        assert!(matches!(store.enqueue_trim(-1, PART), Err(Error::UnknownAsset)));
        let mut trashed = clip.asset.clone();
        trashed["trashedAt"] = json!("2026-12-20T10:00:00Z");
        clip.home.sync(&json!({ "assets": [trashed] }));
        assert!(matches!(store.enqueue_trim(clip.key, PART), Err(Error::Trashed)));
        assert_eq!(clip.queued(), 0);
    }

    #[test]
    fn a_video_nobody_knows_the_length_of_is_not_trimmed() {
        let clip = Clip::new();
        let mut asset = clip.asset.clone();
        asset["durationMs"] = Value::Null;
        clip.home.sync(&json!({ "assets": [asset] }));
        assert!(matches!(clip.home.store.enqueue_trim(clip.key, PART), Err(Error::InvalidTrim)));
    }

    #[test]
    fn undoing_leaves_what_was_trimmed_again_since() {
        let clip = Clip::new();
        let first = clip.trim(PART).expect("something changed");
        let second = clip.trim(OTHER).expect("something changed");
        clip.home.store.undo_trim(first).expect("undo");
        assert_eq!(clip.shown(), (Some(pending(OTHER)), 3_000));
        clip.home.store.undo_trim(second).expect("undo");
        assert_eq!(clip.shown(), (Some(pending(PART)), 4_500));
        assert_eq!(clip.queued(), 4, "the server is asked for both");
    }

    #[test]
    fn a_queued_trim_stays_on_top_of_what_the_server_sends() {
        let clip = Clip::new();
        clip.trim(PART).expect("something changed");
        clip.sync(Some(OTHER), "ready", Some(Uuid::now_v7()));
        assert_eq!((clip.shown(), clip.extent().made), ((Some(pending(PART)), 4_500), None));
        clip.home.refuse();
        assert_eq!(clip.shown(), (Some((OTHER, TrimStatus::Ready { delay_ms: 400 })), 3_000));
    }

    #[test]
    fn a_refused_deletion_brings_the_part_back() {
        let clip = Clip::new();
        let made = Uuid::now_v7();
        clip.sync(Some(PART), "ready", Some(made));
        let (before, extent) = (clip.shown(), clip.extent());
        let id = clip.home.id(clip.key).to_string();
        clip.home.store.enqueue(&[Change::Delete { ids: vec![id] }]).expect("delete");
        assert_eq!(clip.home.store.trimming(clip.key).expect("trimming"), None);
        clip.home.refuse();
        assert_eq!((clip.shown(), clip.extent()), (before, extent));
    }
}
