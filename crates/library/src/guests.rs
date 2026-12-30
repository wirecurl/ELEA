//! What guests sent through links to the user's albums, until the user decided about it. All of it needs the server, no
//! decision is queued, and nothing of it is ever written to this computer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use elea_protocol::{AssetKind, GuestFileFilter, GuestFileState};
use uuid::Uuid;

use crate::backend::Backend;
use crate::edits::bound;
use crate::elea::{self, Client};
use crate::error::{Error, Result};
use crate::model::{AssetRow, GuestBatch, GuestFile, GuestList, GuestSummary, ImageSize, Rendition, flags};
use crate::stay::Stay;
use crate::store::{average_color, rendition_version};
use crate::{Event, Inner, Library, lock, media, refresh};

/// Keys from here on stand for files of guests, above those of hidden photos; a double still tells them apart.
const GUEST_KEYS: i64 = (1 << 52) + (1 << 51) + (1 << 50);

/// The most the server tells at once, and decides about.
const AT_ONCE: u32 = 500;

/// How many bytes of thumbnails stay in memory: those of well over a thousand files.
const KEPT_PICTURES: usize = 64 << 20;

/// What the server told of the files.
#[derive(Debug, Default)]
pub(crate) struct Area {
    summary: Option<GuestSummary>,
    waiting: Listed,
    refused: Listed,
    keys: HashMap<Uuid, i64>,
    /// The next key is that many above [`GUEST_KEYS`]. None is given twice, so no picture of one file is taken for that
    /// of another.
    next: i64,
    /// Counts what the user decided, which an answer to an earlier question does not know.
    decisions: u64,
    /// Counts the questions for the lists.
    asked: u64,
    /// The thumbnails as the server sent them.
    pictures: HashMap<Uuid, Arc<Vec<u8>>>,
    pictures_size: usize,
}

#[derive(Debug, Default)]
struct Listed {
    /// `None` before the server told.
    told: Option<Arc<Told>>,
    /// Whether nothing says that the server has others by now.
    is_current: bool,
    /// The question the answer to which is kept.
    answered: u64,
}

#[derive(Debug, Default)]
struct Told {
    batches: Vec<GuestBatch>,
    files: Vec<Filed>,
}

#[derive(Debug, Clone)]
struct Filed {
    key: i64,
    /// Where its batch is among those told.
    batch: usize,
    file: elea_protocol::GuestFile,
}

impl Told {
    fn without(&self, gone: &HashSet<Uuid>) -> Self {
        let files = self.files.iter().filter(|filed| !gone.contains(&filed.file.id)).cloned().collect();
        Self { batches: self.batches.clone(), files }
    }
}

/// What the user decides about files of guests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestDecision {
    /// Takes them into the user's library and the albums they were sent to; all have to be ready.
    Accept,
    /// Puts them where they can be taken back for a few days.
    Refuse,
    /// Lets refused ones wait again.
    Restore,
    /// Deletes refused ones for good; only for an action the user confirmed.
    Delete,
}

impl GuestDecision {
    fn name(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Refuse => "refuse",
            Self::Restore => "restore",
            Self::Delete => "delete",
        }
    }

    /// Which files it is about.
    fn from(self) -> GuestFileFilter {
        match self {
            Self::Accept | Self::Refuse => GuestFileFilter::Waiting,
            Self::Restore | Self::Delete => GuestFileFilter::Refused,
        }
    }
}

impl GuestSummary {
    fn after(self, decision: GuestDecision, count: usize) -> Self {
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        let Self { enabled, waiting, refused } = self;
        let (waiting, refused) = match decision {
            GuestDecision::Accept => (waiting.saturating_sub(count), refused),
            GuestDecision::Refuse => (waiting.saturating_sub(count), refused.saturating_add(count)),
            GuestDecision::Restore => (waiting.saturating_add(count), refused.saturating_sub(count)),
            GuestDecision::Delete => (waiting, refused.saturating_sub(count)),
        };
        Self { enabled, waiting, refused }
    }
}

impl Area {
    fn list(&self, filter: GuestFileFilter) -> &Listed {
        match filter {
            GuestFileFilter::Waiting => &self.waiting,
            GuestFileFilter::Refused => &self.refused,
        }
    }

    fn list_mut(&mut self, filter: GuestFileFilter) -> &mut Listed {
        match filter {
            GuestFileFilter::Waiting => &mut self.waiting,
            GuestFileFilter::Refused => &mut self.refused,
        }
    }

    fn files(&self) -> impl Iterator<Item = &Filed> {
        [&self.waiting, &self.refused].into_iter().filter_map(|list| list.told.as_ref()).flat_map(|told| &told.files)
    }

    fn keep(&mut self, filter: GuestFileFilter, Answer { batches, files }: Answer) {
        let next = &mut self.next;
        let keyed = files.into_iter().map(|(batch, file)| {
            let key = *self.keys.entry(file.id).or_insert_with(|| {
                *next += 1;
                GUEST_KEYS + *next
            });
            Filed { key, batch, file }
        });
        let told = Told { batches, files: keyed.collect() };
        let list = self.list_mut(filter);
        list.told = Some(Arc::new(told));
        list.is_current = true;
        self.drop_gone_pictures();
    }

    /// Says what came of a decision.
    fn decided(&mut self, decision: GuestDecision, ids: &HashSet<Uuid>) {
        self.decisions += 1;
        self.summary = self.summary.map(|summary| summary.after(decision, ids.len()));
        let list = self.list_mut(decision.from());
        list.told = list.told.take().map(|told| Arc::new(told.without(ids)));
        let other = match decision.from() {
            GuestFileFilter::Waiting => GuestFileFilter::Refused,
            GuestFileFilter::Refused => GuestFileFilter::Waiting,
        };
        self.list_mut(other).is_current = false;
        self.drop_gone_pictures();
    }

    fn drop_gone_pictures(&mut self) {
        let listed: HashSet<Uuid> = self.files().map(|filed| filed.file.id).collect();
        self.pictures.retain(|id, _| listed.contains(id));
        self.pictures_size = self.pictures.values().map(|picture| picture.len()).sum();
    }

    /// Keeps the picture of a file that is still listed.
    fn keep_picture(&mut self, id: Uuid, picture: &Arc<Vec<u8>>) {
        if !self.files().any(|filed| filed.file.id == id) {
            return;
        }
        if self.pictures_size + picture.len() > KEPT_PICTURES {
            self.pictures.clear();
            self.pictures_size = 0;
        }
        self.pictures_size += picture.len();
        if let Some(before) = self.pictures.insert(id, Arc::clone(picture)) {
            self.pictures_size -= before.len();
        }
    }

    fn forget_files(&mut self) {
        // What is on its way is for nobody any more.
        self.decisions += 1;
        self.waiting = Listed::default();
        self.refused = Listed::default();
        self.keys.clear();
        self.pictures.clear();
        self.pictures_size = 0;
    }
}

/// A file as a timeline shows it. Each batch is a day of its own, the latest first, so that sections by day are batches.
fn row(Filed { key, batch, file }: &Filed) -> AssetRow {
    let thumbhash = file.thumbhash.as_deref();
    #[expect(clippy::cast_possible_truncation, reason = "more digits than the layout needs")]
    let ratio = match (file.width, file.height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => (f64::from(width) / f64::from(height)) as f32,
        _ => 1.0,
    };
    let days = i64::try_from(*batch).unwrap_or(i64::MAX);
    AssetRow {
        key: *key,
        local_time: file.sent_at.unix_timestamp(),
        placed_time: days.saturating_mul(-86_400),
        ratio,
        color: average_color(thumbhash),
        flags: if file.kind == Some(AssetKind::Video) { flags::VIDEO } else { 0 },
        duration_ms: file.duration_ms.and_then(|duration| u32::try_from(duration).ok()).unwrap_or(0),
        version: rendition_version(thumbhash),
        stack: 0,
    }
}

impl From<elea_protocol::GuestBatch> for GuestBatch {
    fn from(batch: elea_protocol::GuestBatch) -> Self {
        Self {
            id: batch.id.to_string(),
            guest: batch.guest_name,
            sent_at: batch.created_at.unix_timestamp(),
            album: batch.album.map(|album| album.name),
            link: batch.link_label,
        }
    }
}

/// How much there is; `None` when the server does not say, as one that does not know what guests are.
pub(crate) async fn count(client: &Client) -> std::result::Result<Option<GuestSummary>, elea::Error> {
    match client.guest_files(GuestFileFilter::Waiting, 0, 1).await {
        Ok(page) => Ok(Some(GuestSummary { enabled: page.enabled, waiting: page.waiting, refused: page.refused })),
        Err(elea::Error::Api { .. } | elea::Error::Malformed(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// What the server has, by batch: each file with where its batch is.
#[derive(Debug, Clone)]
struct Answer {
    batches: Vec<GuestBatch>,
    files: Vec<(usize, elea_protocol::GuestFile)>,
}

/// All of them, each once: a decision made meanwhile moves others up into the page before.
async fn all(client: &Client, filter: GuestFileFilter) -> std::result::Result<Answer, elea::Error> {
    let (mut batches, mut files) = (Vec::new(), Vec::new());
    let (mut places, mut seen) = (HashMap::new(), HashSet::new());
    let mut offset = 0;
    loop {
        let page = client.guest_files(filter, offset, AT_ONCE).await?;
        let is_last = !page.has_more || page.files.is_empty();
        for batch in page.batches {
            places.entry(batch.id).or_insert_with(|| {
                batches.push(GuestBatch::from(batch));
                batches.len() - 1
            });
        }
        files.extend(page.files.into_iter().filter_map(|file| {
            let batch = *places.get(&file.batch_id)?;
            seen.insert(file.id).then_some((batch, file))
        }));
        if is_last {
            // What came in meanwhile may stand between two parts of a batch.
            files.sort_by_key(|(batch, _)| *batch);
            return Ok(Answer { batches, files });
        }
        offset += AT_ONCE;
    }
}

impl Library {
    /// How much guests sent that the user has yet to decide about; `None` until the server said, or when it does not
    /// know what guests are.
    #[must_use]
    pub fn guest_summary(&self) -> Option<GuestSummary> {
        lock(&self.inner.guests).summary
    }

    /// The files as [`Library::load_guest_files`] got them, in the order of [`Scope::Guests`](crate::Scope::Guests).
    #[must_use]
    pub fn guest_files(&self, filter: GuestFileFilter) -> GuestList {
        let (told, is_current) = {
            let area = lock(&self.inner.guests);
            let list = area.list(filter);
            (list.told.clone(), list.is_current)
        };
        let Some(told) = told else { return GuestList::default() };
        let files = told.files.iter().map(|Filed { key, batch, file }| GuestFile {
            key: *key,
            id: file.id.to_string(),
            batch: *batch,
            state: file.state,
            is_video: file.kind == Some(AssetKind::Video),
            duration_ms: file.duration_ms,
            deleted_at: file.deleted_at.unix_timestamp(),
            duplicate: file.duplicate,
        });
        GuestList { files: files.collect(), batches: told.batches.clone(), is_known: true, is_current }
    }

    /// Asks for all the files there are. Blocks; call it from a worker thread.
    pub fn load_guest_files(&self, filter: GuestFileFilter) -> Result<()> {
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        loop {
            let (decisions, asked) = {
                let mut area = lock(&self.inner.guests);
                area.asked += 1;
                (area.decisions, area.asked)
            };
            let told = self.inner.runtime.block_on(all(client, filter));
            let told = self.inner.noting(client, told);
            let kept = session.stay.keep(|| {
                let mut area = lock(&self.inner.guests);
                if area.list(filter).answered > asked {
                    return true;
                }
                match &told {
                    Ok(_) if area.decisions != decisions => return false,
                    Ok(answer) => {
                        area.keep(filter, answer.clone());
                        area.list_mut(filter).answered = asked;
                    }
                    Err(_) => area.list_mut(filter).is_current = false,
                }
                true
            });
            match kept {
                None => return Err(Error::SignedOut),
                // The user decided something meanwhile.
                Some(false) => {}
                Some(true) => {
                    self.inner.events.send(Event::GuestsChanged);
                    return told.map(drop);
                }
            }
        }
    }

    /// Makes a decision about the files with these ids: about all of them or, when the server refuses a part, about what
    /// came before that. After a failure the list was asked for again, as the server may have done it all the same.
    /// Blocks; call it from a worker thread.
    pub fn decide_guest_files(&self, ids: &[String], decision: GuestDecision) -> Result<()> {
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let ids: Vec<Uuid> = ids
            .iter()
            .map(|id| Uuid::parse_str(id))
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| Error::UnknownGuestFile)?;
        let decided = ids.chunks(AT_ONCE as usize).try_for_each(|part| {
            let sent = self.inner.runtime.block_on(client.decide_guest_files(decision.name(), part));
            self.inner.noting(client, sent)?;
            let part = part.iter().copied().collect();
            session.stay.keep(|| lock(&self.inner.guests).decided(decision, &part)).ok_or(Error::SignedOut)?;
            self.inner.events.send(Event::GuestsChanged);
            Ok(())
        });
        if decided.is_err() && !session.stay.has_ended() {
            {
                let mut area = lock(&self.inner.guests);
                area.decisions += 1;
                area.list_mut(decision.from()).is_current = false;
            }
            // When that fails as well, the list says so.
            let _ = self.load_guest_files(decision.from());
        }
        // For what came into the library, the notices and how much there is.
        refresh(&self.inner);
        decided
    }

    /// Forgets the files and their pictures, for when nobody looks at them any more.
    pub fn forget_guest_files(&self) {
        lock(&self.inner.guests).forget_files();
        self.inner.events.send(Event::GuestsChanged);
    }

    pub(crate) fn guest_rows(&self, filter: GuestFileFilter) -> Vec<AssetRow> {
        let Some(told) = lock(&self.inner.guests).list(filter).told.clone() else { return Vec::new() };
        told.files.iter().map(row).collect()
    }

    pub(crate) fn guest_file(&self, key: i64) -> Option<elea_protocol::GuestFile> {
        if key < GUEST_KEYS {
            return None;
        }
        let area = lock(&self.inner.guests);
        area.files().find(|filed| filed.key == key).map(|filed| filed.file.clone())
    }

    /// The picture the server made of a file, or of a frame of it. The file itself is a stranger's and never read here.
    pub(crate) fn guest_picture(&self, file: &elea_protocol::GuestFile, size: ImageSize) -> Result<Rendition> {
        if file.state != GuestFileState::Ready {
            return Err(Error::NotKept);
        }
        let is_preview = matches!(size, ImageSize::Large | ImageSize::Full);
        if !is_preview && let Some(kept) = self.kept_guest_thumbnail(file.id) {
            return guest_rendition(file, &kept, size, false);
        }
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let sent = self.inner.runtime.block_on(client.guest_picture(file.id, is_preview));
        let picture = Arc::new(self.inner.noting(client, sent)?);
        if !is_preview {
            session.stay.keep(|| lock(&self.inner.guests).keep_picture(file.id, &picture)).ok_or(Error::SignedOut)?;
        }
        guest_rendition(file, &picture, size, false)
    }

    /// The same as far as it is in memory; the thumbnail stands in for a larger picture.
    pub(crate) fn kept_guest_picture(&self, file: &elea_protocol::GuestFile, size: ImageSize) -> Result<Rendition> {
        let kept = self.kept_guest_thumbnail(file.id).ok_or(Error::NotKept)?;
        guest_rendition(file, &kept, size, matches!(size, ImageSize::Large | ImageSize::Full))
    }

    fn kept_guest_thumbnail(&self, id: Uuid) -> Option<Arc<Vec<u8>>> {
        lock(&self.inner.guests).pictures.get(&id).cloned()
    }
}

fn guest_rendition(
    file: &elea_protocol::GuestFile,
    picture: &[u8],
    size: ImageSize,
    stands_in: bool,
) -> Result<Rendition> {
    let version = rendition_version(file.thumbhash.as_deref());
    Ok(Rendition { image: media::decode(picture, bound(size))?, version, stands_in })
}

/// How many decisions were made, for [`keep_count`].
pub(crate) fn decisions(inner: &Inner) -> u64 {
    lock(&inner.guests).decisions
}

/// Holds how much the server counted since so many `decisions`, unless the user decided something meanwhile.
pub(crate) fn keep_count(inner: &Inner, stay: &Stay, decisions: u64, summary: GuestSummary) {
    let changed = stay.keep(|| {
        let mut area = lock(&inner.guests);
        if area.decisions != decisions || area.summary == Some(summary) {
            return false;
        }
        area.summary = Some(summary);
        true
    });
    if changed == Some(true) {
        inner.events.send(Event::GuestsChanged);
    }
}

/// Leaves nothing of it for whoever signs in next.
pub(crate) fn forget(inner: &Inner) {
    let mut area = lock(&inner.guests);
    area.forget_files();
    area.summary = None;
    drop(area);
    inner.events.send(Event::GuestsChanged);
}

pub(crate) type Held = Mutex<Area>;

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;

    #[test]
    fn pictures_make_room_for_others_and_only_of_what_is_listed() {
        let mut area = Area::default();
        let [one, other] = [1, 2].map(Uuid::from_u128);
        let file = |id: Uuid| elea_protocol::GuestFile {
            id,
            batch_id: Uuid::from_u128(3),
            state: GuestFileState::Ready,
            filename: "IMG".to_owned(),
            bytes: 1,
            sent_at: OffsetDateTime::UNIX_EPOCH,
            refused_at: None,
            deleted_at: OffsetDateTime::UNIX_EPOCH,
            kind: Some(AssetKind::Image),
            width: None,
            height: None,
            duration_ms: None,
            taken_at: None,
            thumbhash: None,
            duplicate: None,
        };
        let files = [one, other].map(|id| (0, file(id)));
        area.keep(GuestFileFilter::Waiting, Answer { batches: Vec::new(), files: files.to_vec() });

        area.keep_picture(Uuid::from_u128(4), &Arc::new(vec![0; 8]));
        assert_eq!(area.pictures_size, 0, "it is gone");
        area.keep_picture(one, &Arc::new(vec![0; 8]));
        area.keep_picture(one, &Arc::new(vec![0; 6]));
        assert_eq!((area.pictures.len(), area.pictures_size), (1, 6));
        area.keep_picture(other, &Arc::new(vec![0; KEPT_PICTURES]));
        assert_eq!((area.pictures.contains_key(&one), area.pictures_size), (false, KEPT_PICTURES));
        area.decided(GuestDecision::Refuse, &HashSet::from([other]));
        assert_eq!(area.pictures_size, 0);
    }
}
