//! Hiding photos and videos, and the area that shows its user what they hide: only the server tells of it, once they
//! have confirmed who they are, and nothing of it is ever written to this computer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use elea_protocol::{AssetKind, ConfirmationPurpose, HiddenAsset, PasswordConfirmation, PhotoToHide};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::backend::{Backend, elea_id};
use crate::changes::Change;
use crate::edits::bound;
use crate::elea::{self, Sight, code};
use crate::error::{Error, Result};
use crate::export::ExportControl;
use crate::model::{AssetRow, HidingFacts, ImageSize, Rendition, flags};
use crate::store::{average_color, rendition_version};
use crate::{Event, Inner, Library, MAX_COMMAND_ASSETS, ServerKind, lock, media, refresh};

/// Keys from here on stand for hidden photos while the area shows them. An album would need 2^51 entries to get here,
/// and a double, which the interface counts keys in, still tells the ones above apart.
const HIDDEN_KEYS: i64 = (1 << 52) + (1 << 51);

/// The most the server tells at once.
const AT_ONCE: u32 = 500;

/// What the area shows while it is open.
#[derive(Debug, Default)]
pub(crate) struct Area {
    opened: Option<Opened>,
    /// The next key is that many above [`HIDDEN_KEYS`]. None is given twice, so no picture of one photo is taken for
    /// that of another after it was closed.
    next: i64,
    /// Counts openings and closings, so what was asked before one means nothing after it.
    turn: u64,
    /// Counts the questions for what there is, of which only the last one is of use.
    asked: u64,
    /// The server is being told that it is closed, which must not come after it was opened again.
    closing: Option<JoinHandle<()>>,
}

#[derive(Debug, Default)]
struct Opened {
    keys: HashMap<Uuid, i64>,
    /// The newest first; `None` before the server told.
    assets: Option<Arc<Vec<(i64, HiddenAsset)>>>,
}

impl Area {
    /// Forgets what the server told. Says whether there was something open.
    fn forget(&mut self) -> bool {
        self.turn += 1;
        self.opened.take().is_some()
    }

    fn keep(&mut self, assets: Vec<HiddenAsset>) {
        let Some(opened) = &mut self.opened else { return };
        let next = &mut self.next;
        let keyed = assets.into_iter().map(|hidden| {
            let key = *opened.keys.entry(hidden.asset.id).or_insert_with(|| {
                *next += 1;
                HIDDEN_KEYS + *next
            });
            (key, hidden)
        });
        opened.assets = Some(Arc::new(keyed.collect()));
    }

    fn find(&self, key: i64) -> Option<HiddenAsset> {
        let assets = self.opened.as_ref()?.assets.as_ref()?;
        assets.iter().find(|(known, _)| *known == key).map(|(_, hidden)| hidden.clone())
    }
}

/// What hiding the `asked` assets comes to when the server told this about their photos. Two of its answers may tell of
/// the same one, which has an asset in both questions or a stack that goes on in the other.
fn facts_of(photos: &[PhotoToHide], asked: &HashSet<Uuid>) -> HidingFacts {
    let mut facts = HidingFacts::default();
    let mut seen = HashSet::new();
    for photo in photos.iter().filter(|photo| seen.insert(photo.asset_ids.first())) {
        facts.along += u32::from(!photo.asset_ids.iter().any(|id| asked.contains(id)));
        facts.in_shared_library += u32::from(photo.in_shared_library);
        facts.leaving_albums += u32::from(photo.leaves_albums);
    }
    facts
}

/// A hidden photo as the timeline of the area shows it.
fn row(key: i64, hidden: &HiddenAsset, shared: Option<Uuid>) -> AssetRow {
    let asset = &hidden.asset;
    let local_time = match asset.capture {
        Some(capture) => capture.local.assume_utc().unix_timestamp(),
        None => hidden.created_at.unix_timestamp(),
    };
    let thumbhash = asset.thumbhash.as_deref();
    let set = |is_set: bool, flag: u32| if is_set { flag } else { 0 };
    #[expect(clippy::cast_possible_truncation, reason = "more digits than the layout needs")]
    let ratio = asset.aspect_ratio as f32;
    AssetRow {
        key,
        local_time,
        placed_time: local_time,
        ratio,
        color: average_color(thumbhash),
        flags: set(asset.kind == AssetKind::Video, flags::VIDEO)
            | set(asset.live_photo, flags::LIVE_PHOTO)
            | set(hidden.trash.is_some(), flags::TRASHED)
            | set(Some(asset.library_id) == shared, flags::SHARED)
            | flags::SAVABLE,
        duration_ms: asset.duration_ms.and_then(|duration| u32::try_from(duration).ok()).unwrap_or(0),
        version: rendition_version(thumbhash),
        stack: 0,
    }
}

/// What to do with hidden photos in their area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenAction {
    /// Shows them where they were, with the rest of their stacks and what has the same file.
    Unhide,
    /// Puts them into the trash, of the shared library for everybody. They stay hidden.
    Trash,
    /// Takes them out of the trash. They stay hidden.
    Restore,
    /// Deletes them for good, which have to be in the trash; only for an action the user confirmed.
    Delete,
}

impl HiddenAction {
    fn name(self) -> &'static str {
        match self {
            Self::Unhide => "unhide",
            Self::Trash => "trash",
            Self::Restore => "restore",
            Self::Delete => "delete",
        }
    }
}

impl Library {
    /// Hides assets from the user alone, with the rest of their stacks. Returns what [`Library::undo_hiding`] takes.
    /// Elea only.
    pub fn hide(&self, keys: &[i64]) -> Result<String> {
        let commands = self.queue_through(|kind| match kind {
            ServerKind::Elea => self.inner.store.enqueue_hiding(keys, MAX_COMMAND_ASSETS),
            ServerKind::Immich => Err(Error::Unsupported),
        })?;
        Ok(commands.iter().map(Uuid::to_string).collect::<Vec<_>>().join(" "))
    }

    /// Takes back what [`Library::hide`] did, which the server allows for five minutes.
    pub fn undo_hiding(&self, undo: &str) -> Result<()> {
        // Made by this library a moment ago, so one it cannot read is none.
        let commands: Vec<Uuid> = undo
            .split(' ')
            .map(Uuid::parse_str)
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| Error::Unsupported)?;
        let changes: Vec<Change> = commands.into_iter().map(|command| Change::UndoHiding { command }).collect();
        self.queue_through(|_| self.inner.store.enqueue(&changes))
    }

    /// What hiding these assets comes to. Blocks; call it from a worker thread.
    pub fn hiding_facts(&self, keys: &[i64]) -> Result<HidingFacts> {
        let Backend::Elea(client) = self.live_session()?.backend else { return Err(Error::Unsupported) };
        let ids = self.inner.store.asset_ids(keys)?;
        let ids = ids.iter().map(|id| elea_id(id)).collect::<Result<Vec<_>>>()?;
        let mut photos = Vec::new();
        for part in ids.chunks(MAX_COMMAND_ASSETS) {
            let told = self.inner.noting(&client, self.inner.runtime.block_on(client.hiding_preview(part)))?;
            photos.extend(told.photos);
        }
        Ok(facts_of(&photos, &ids.into_iter().collect()))
    }

    /// Whether the area shows what is in it.
    #[must_use]
    pub fn is_hidden_open(&self) -> bool {
        lock(&self.inner.hidden).opened.as_ref().is_some_and(|opened| opened.assets.is_some())
    }

    /// Opens the area with the password of the account and asks for what is in it, unless it is closed again before the
    /// server answers. Blocks; call it from a worker thread.
    pub fn open_hidden(&self, password: &str) -> Result<()> {
        let Backend::Elea(client) = self.live_session()?.backend else { return Err(Error::Unsupported) };
        let (turn, closing) = {
            let mut area = lock(&self.inner.hidden);
            (area.turn, area.closing.take())
        };
        let body = PasswordConfirmation { password: password.to_owned(), purpose: ConfirmationPurpose::Hidden };
        let confirmed = self.inner.runtime.block_on(async {
            if let Some(closing) = closing {
                // It has nothing to say, not even when it failed.
                let _ = closing.await;
            }
            client.confirm(&body).await
        });
        self.inner.noting(&client, confirmed)?;
        let is_wanted = {
            let mut area = lock(&self.inner.hidden);
            let is_wanted = area.turn == turn;
            if is_wanted {
                area.turn += 1;
                area.opened = Some(Opened::default());
            }
            is_wanted
        };
        if !is_wanted {
            // The user has left meanwhile.
            self.tell_hidden_closed();
            return Ok(());
        }
        self.load_hidden().inspect_err(|_| self.close_hidden())
    }

    /// Forgets what the server told at once, and has it tell nothing more. Out of reach it closes by itself.
    pub fn close_hidden(&self) {
        if lock(&self.inner.hidden).forget() {
            self.tell_hidden_closed();
            self.inner.events.send(Event::HiddenChanged);
        }
    }

    fn tell_hidden_closed(&self) {
        let Some(Backend::Elea(client)) = self.inner.live_session().map(|session| session.backend) else { return };
        let telling = self.inner.runtime.spawn(async move {
            // Five minutes after it was asked last the server closes it on its own.
            let _ = client.close_hidden().await;
        });
        lock(&self.inner.hidden).closing = Some(telling);
    }

    /// Asks for all there is, which [`Scope::Hidden`](crate::Scope::Hidden) shows then. Blocks; call it from a worker
    /// thread.
    pub(crate) fn load_hidden(&self) -> Result<()> {
        let (turn, asked) = {
            let mut area = lock(&self.inner.hidden);
            area.asked += 1;
            (area.turn, area.asked)
        };
        let assets = self.inside(async |client| {
            let mut assets: Vec<HiddenAsset> = Vec::new();
            let mut offset = 0;
            loop {
                let page = client.hidden_assets(offset, AT_ONCE).await?;
                let is_last = !page.has_more || page.assets.is_empty();
                assets.extend(page.assets);
                if is_last {
                    return Ok(assets);
                }
                offset += AT_ONCE;
            }
        })?;
        // What was hidden meanwhile moves others down into the page after.
        let mut seen = HashSet::new();
        let assets = assets.into_iter().filter(|hidden| seen.insert(hidden.asset.id)).collect();
        {
            let mut area = lock(&self.inner.hidden);
            if (area.turn, area.asked) != (turn, asked) {
                return Ok(());
            }
            area.keep(assets);
        }
        self.inner.events.send(Event::HiddenChanged);
        Ok(())
    }

    pub(crate) fn hidden_rows(&self) -> Result<Vec<AssetRow>> {
        let shared = self.inner.store.shared_library_id()?.and_then(|id| Uuid::parse_str(&id).ok());
        let assets = lock(&self.inner.hidden).opened.as_ref().and_then(|opened| opened.assets.clone());
        Ok(assets.iter().flat_map(|assets| assets.iter()).map(|(key, hidden)| row(*key, hidden, shared)).collect())
    }

    /// Lets the server know that somebody is there, or it closes the area. Blocks; call it from a worker thread.
    pub fn keep_hidden_open(&self) -> Result<()> {
        self.inside(async |client| client.hidden_assets(0, 1).await).map(drop)
    }

    /// Does this to what is in the area under these keys, all of it or, when the server refuses a part, what came before
    /// that. Blocks; call it from a worker thread.
    pub fn change_hidden(&self, keys: &[i64], action: HiddenAction) -> Result<()> {
        let ids: Vec<Uuid> = {
            let area = lock(&self.inner.hidden);
            keys.iter().filter_map(|key| area.find(*key)).map(|hidden| hidden.asset.id).collect()
        };
        let changed = self.inside(async |client| {
            for part in ids.chunks(MAX_COMMAND_ASSETS) {
                client.change_hidden(action.name(), part).await?;
            }
            Ok(())
        });
        // Also after a failure nobody can tell from here what was done.
        refresh(&self.inner);
        let loaded = self.load_hidden();
        changed.and(loaded)
    }

    /// What `ask` gets from the server, noticing when that has closed the area by itself.
    fn inside<T>(&self, ask: impl AsyncFnOnce(&elea::Client) -> std::result::Result<T, elea::Error>) -> Result<T> {
        let Backend::Elea(client) = self.live_session()?.backend else { return Err(Error::Unsupported) };
        let turn = lock(&self.inner.hidden).turn;
        let answer = self.inner.noting(&client, self.inner.runtime.block_on(ask(&client)));
        if let Err(Error::Elea(error)) = &answer
            && error.code() == Some(code::CONFIRMATION_REQUIRED)
        {
            let mut area = lock(&self.inner.hidden);
            if area.turn == turn && area.forget() {
                drop(area);
                self.inner.events.send(Event::HiddenChanged);
            }
        }
        answer
    }

    pub(crate) fn hidden_asset(&self, key: i64) -> Option<HiddenAsset> {
        if key < HIDDEN_KEYS { None } else { lock(&self.inner.hidden).find(key) }
    }

    /// The picture of a hidden photo, which stays in memory.
    pub(crate) fn hidden_picture(&self, hidden: &HiddenAsset, size: ImageSize) -> Result<Rendition> {
        let is_preview = matches!(size, ImageSize::Large | ImageSize::Full);
        let id = hidden.asset.id;
        let bytes = self.inside(async |client| client.rendition_in(Sight::Hidden, id, is_preview).await)?;
        let version = rendition_version(hidden.asset.thumbhash.as_deref());
        Ok(Rendition { image: media::decode(&bytes, bound(size))?, version, stands_in: false })
    }

    /// Saves the file of a hidden photo, which the user asked for.
    pub(crate) fn export_hidden(
        &self,
        hidden: &HiddenAsset,
        directory: &Path,
        control: &ExportControl,
    ) -> Result<PathBuf> {
        let Backend::Elea(client) = self.backend()? else { return Err(Error::Unsupported) };
        self.export_attachment(&client, Sight::Hidden, hidden.asset.id, directory, control)
    }
}

/// Leaves nothing of the area for whoever signs in next.
pub(crate) fn forget(inner: &Inner) {
    if lock(&inner.hidden).forget() {
        inner.events.send(Event::HiddenChanged);
    }
}

pub(crate) type Held = Mutex<Area>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_photo_once_that_two_answers_tell_of() {
        let [asked, copy, mate, other] = [1, 2, 3, 4].map(Uuid::from_u128);
        let photo = |asset_ids: &[Uuid], in_shared_library, leaves_albums| PhotoToHide {
            asset_ids: asset_ids.to_vec(),
            in_shared_library,
            contributed: Vec::new(),
            leaves_albums,
        };
        let first = [photo(&[asked, copy], true, true), photo(&[mate], false, true)];
        let second = [photo(&[mate], false, true), photo(&[asked, copy], true, true), photo(&[other], true, false)];

        let facts = facts_of(&[first.as_slice(), &second].concat(), &HashSet::from([copy, other]));

        assert_eq!(facts, HidingFacts { along: 1, in_shared_library: 2, leaving_albums: 2 });
    }
}
