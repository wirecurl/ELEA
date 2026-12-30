//! Copies of photos and videos to pass on, which do not tell where they were taken or with what. The server makes them
//! and keeps them only for as long as somebody asks for them. Elea only.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use elea_editing::Settings;
use elea_protocol::{COPY_SIDES, CopyRequest};
use reqwest::header::{CONTENT_DISPOSITION, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::Instant;
use uuid::Uuid;

use crate::backend::{Backend, Download, elea_id};
use crate::elea::{self, code};
use crate::export::{self, ExportControl};
use crate::{Error, ErrorKind, Inner, Library, Result, lock, update_account};

/// How often copies that got lost are ordered anew before the user is asked.
const MOST_LOST: u32 = 3;
/// How often it is looked whether the server has heard of every change.
const QUEUE_LOOK: Duration = Duration::from_millis(200);

/// When the server is asked again.
#[derive(Debug, Clone, Copy)]
struct Pace {
    first: Duration,
    longest: Duration,
    /// How long it may be out of reach, about as long as it waits for a sign of life.
    bridge: Duration,
}

const PACE: Pace =
    Pace { first: Duration::from_millis(500), longest: Duration::from_secs(5), bridge: Duration::from_secs(120) };

/// How copies are to be.
#[derive(Debug, Clone, PartialEq)]
pub struct CopyWish {
    /// The pixels of the longer side of a photo at most, one of [`COPY_SIDES`], and for a video its light version;
    /// `None` for full size.
    pub longest_side: Option<u32>,
    pub keep_place: bool,
    /// What is written on photos.
    pub text: Option<String>,
    /// The states to copy the one photo in, `None` for its file as it is; empty for assets as they show.
    pub versions: Vec<Option<Settings>>,
}

/// An asset to copy, and as which of the [`CopyWish::versions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Item {
    asset: Uuid,
    version: Option<usize>,
}

/// An order as it is sent. Its versions go as they came, with what a later version of this library may know.
#[derive(Debug, Serialize)]
pub(crate) struct Sent {
    #[serde(flatten)]
    copies: CopyRequest,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    versions: Vec<SentVersion>,
}

#[derive(Debug, Serialize)]
struct SentVersion {
    edit: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<Value>,
}

/// What is suggested for the next copies. That a place was kept is not remembered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LastCopies {
    pub longest_side: Option<u32>,
    pub text: String,
}

impl Default for LastCopies {
    fn default() -> Self {
        Self { longest_side: Some(COPY_SIDES[0]), text: String::new() }
    }
}

/// Where copies are saved. No file is ever replaced there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyTarget {
    /// The one copy, under this name or that with a number, and with the extension of what the server made.
    File(PathBuf),
    /// All of them, under the names the server gives them.
    Folder(PathBuf),
}

/// Copies the server took the order for. It is good for [`Library::save_copies`] until all are saved: once that ended
/// early, it goes on with those that are missing.
#[derive(Debug)]
pub struct CopyOrder {
    client: elea::Client,
    items: Vec<Item>,
    wish: CopyWish,
    file_name: Option<String>,
    run: Mutex<Run>,
    pace: Pace,
}

#[derive(Debug, Default)]
struct Run {
    /// `None` once the server gave the order up.
    id: Option<Uuid>,
    /// What that order was for. The server counts versions by their places in it.
    ordered: Vec<Item>,
    saved: HashMap<Item, PathBuf>,
}

impl CopyOrder {
    /// The name to suggest for a single copy.
    #[must_use]
    pub fn file_name(&self) -> Option<&str> {
        self.file_name.as_deref()
    }

    /// Those no copy was saved of yet.
    fn left(&self) -> Vec<Item> {
        let run = lock(&self.run);
        self.items.iter().copied().filter(|item| !run.saved.contains_key(item)).collect()
    }
}

fn request(items: &[Item], wish: &CopyWish) -> Sent {
    let mut asset_ids: Vec<_> = items.iter().map(|item| item.asset).collect();
    asset_ids.dedup();
    let versions = items.iter().filter_map(|item| wish.versions.get(item.version?)).map(|state| {
        let (edit, style) = Settings::to_send(state.as_ref());
        SentVersion { edit, style }
    });
    Sent {
        versions: versions.collect(),
        copies: CopyRequest {
            asset_ids,
            longest_side: wish.longest_side,
            keep_place: wish.keep_place,
            text: wish.text.clone(),
            versions: Vec::new(),
        },
    }
}

/// What came of [`Library::save_copies`].
#[derive(Debug)]
pub struct SavedCopies {
    /// Those that are there, in the order they were asked for.
    pub files: Vec<PathBuf>,
    /// How many are not.
    pub missing: usize,
    /// What kept it from going on; without it the server could not make those that are missing.
    pub error: Option<Error>,
}

const THOUSAND: u32 = 1000;

/// Follows copies on their way and ends that, also before it begins.
#[derive(Debug, Default)]
pub struct CopyControl {
    export: ExportControl,
    total: AtomicU32,
    made: AtomicU32,
    fetched: AtomicU32,
    bytes: AtomicU64,
    size: AtomicU64,
}

/// How far copies are.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CopyingProgress {
    pub total: u32,
    /// Those the server is done with.
    pub made: u32,
    /// Those that were fetched, once all are made.
    pub fetched: u32,
    /// How much of the one that comes now is there, from 0 to 1.
    pub part: f64,
}

impl CopyControl {
    /// Ends it. What is saved already stays.
    pub fn stop(&self) {
        self.export.stop();
    }

    #[must_use]
    pub fn progress(&self) -> CopyingProgress {
        let (bytes, size) = (self.bytes.load(Ordering::Relaxed), self.size.load(Ordering::Relaxed));
        let thousandths = bytes.saturating_mul(THOUSAND.into()).checked_div(size).unwrap_or_default();
        CopyingProgress {
            total: self.total.load(Ordering::Relaxed),
            made: self.made.load(Ordering::Relaxed),
            fetched: self.fetched.load(Ordering::Relaxed),
            part: f64::from(u32::try_from(thousandths).unwrap_or(THOUSAND).min(THOUSAND)) / f64::from(THOUSAND),
        }
    }

    fn comes(&self, size: Option<u64>) {
        self.bytes.store(0, Ordering::Relaxed);
        self.size.store(size.unwrap_or_default(), Ordering::Relaxed);
    }
}

impl Library {
    /// Whether the server makes copies to pass on, as far as it has said.
    #[must_use]
    pub fn makes_copies(&self) -> bool {
        self.account().is_some_and(|account| account.makes_copies())
    }

    /// Whether it makes them of several versions of a photo, too.
    #[must_use]
    pub fn copies_versions(&self) -> bool {
        self.account().is_some_and(|account| account.copies_versions())
    }

    /// What is suggested for the next copies.
    #[must_use]
    pub fn last_copies(&self) -> LastCopies {
        self.session().map(|session| session.file.copies).unwrap_or_default()
    }

    /// Orders copies of assets in the user's libraries, or of versions of a single photo, and remembers how they are to
    /// be. The server first hears of every change that waits for it, or a copy could show what an edit took away.
    /// Blocks; call it from a worker thread.
    pub fn order_copies(&self, keys: &[i64], wish: &CopyWish, control: &CopyControl) -> Result<CopyOrder> {
        let of_versions = !wish.versions.is_empty();
        if !self.makes_copies() || of_versions && (!self.copies_versions() || keys.len() != 1) {
            return Err(Error::Unsupported);
        }
        let session = self.live_session()?;
        let Backend::Elea(client) = session.backend else { return Err(Error::Unsupported) };
        let mut assets = Vec::with_capacity(keys.len());
        for &key in keys {
            // What the user hides or sees through an album alone is not theirs to pass on like this.
            if self.hidden_asset(key).is_some() || self.inner.store.seen_asset(key)?.is_some() {
                return Err(Error::Unsupported);
            }
            assets.push(elea_id(&self.asset_id(key)?)?);
        }
        let has_photos = self.inner.store.has_photos(keys)?;
        update_account(&self.inner, &session.stay, |file| {
            let before = file.copies.clone();
            // A video has a single smaller size, so that one says nothing about photos.
            if has_photos || wish.longest_side.is_none() {
                file.copies.longest_side = wish.longest_side;
            }
            if let Some(text) = &wish.text {
                file.copies.text.clone_from(text);
            }
            file.copies != before
        })?;
        let items: Vec<_> = match assets[..] {
            [asset] if of_versions => (0..wish.versions.len()).map(|n| Item { asset, version: Some(n) }).collect(),
            _ => assets.into_iter().map(|asset| Item { asset, version: None }).collect(),
        };
        let ordered = self.exporting(&control.export, async {
            self.inner.changes_sent().await?;
            let file_name = match items[..] {
                [Item { asset, .. }] => Some(name_of(&client.asset(asset).await?, wish, has_photos)),
                _ => None,
            };
            let id = client.order_copies(&request(&items, wish)).await?;
            Ok((id, file_name))
        });
        let (id, file_name) = self.inner.noting(&client, ordered)?;
        let run = Mutex::new(Run { id: Some(id), ordered: items.clone(), saved: HashMap::new() });
        Ok(CopyOrder { client, items, wish: wish.clone(), file_name, run, pace: PACE })
    }

    /// Waits until the copies are made and saves them, but for those that are saved by now. A connection that is gone
    /// for a while and an order the server gave up meanwhile do not end it. The server drops the copies then, unless
    /// they can still be fetched once it is in reach again. Blocks; call it from a worker thread.
    pub fn save_copies(&self, order: &CopyOrder, target: &CopyTarget, control: &CopyControl) -> SavedCopies {
        let saved = self.exporting(&control.export, order.save(target, control));
        let error = self.inner.noting(&order.client, saved).err();
        if error.as_ref().is_none_or(|error| error.kind() != ErrorKind::Offline) {
            self.forget_copies(order);
        }
        let run = lock(&order.run);
        // Whoever takes the folder away takes what was saved in it.
        let files: Vec<_> =
            order.items.iter().filter_map(|item| run.saved.get(item)).filter(|file| file.exists()).cloned().collect();
        SavedCopies { missing: order.items.len() - files.len(), files, error }
    }

    /// Tells the server in the background that nobody wants the copies any more.
    pub fn forget_copies(&self, order: &CopyOrder) {
        let Some(id) = lock(&order.run).id.take() else { return };
        let client = order.client.clone();
        // One that does not hear of it lets go of them by itself after a while.
        self.inner.runtime.spawn(async move { client.forget_copies(id).await });
    }
}

impl Inner {
    /// Waits until the server has heard of every change made here.
    async fn changes_sent(&self) -> Result<()> {
        while self.store.pending_changes()? > 0 {
            if let Some((reason, _)) = lock(&self.held_up).clone() {
                return Err(Error::HeldUp(reason));
            }
            tokio::time::sleep(QUEUE_LOOK).await;
        }
        Ok(())
    }
}

impl CopyOrder {
    async fn save(&self, target: &CopyTarget, control: &CopyControl) -> Result<()> {
        control.total.store(count(self.items.len()), Ordering::Relaxed);
        let mut lost = 0;
        loop {
            let known = lock(&self.run).id;
            let id = if let Some(id) = known {
                id
            } else {
                let left = self.left();
                let request = request(&left, &self.wish);
                let id = self.bridged(|| async { Ok(self.client.order_copies(&request).await?) }).await?;
                let mut run = lock(&self.run);
                run.id = Some(id);
                run.ordered = left;
                id
            };
            match self.fetch(id, target, control).await {
                // Nobody asked for it while the user chose a folder or the computer slept, or the server started anew.
                Err(Error::Elea(error)) if error.code() == Some(code::COPY_NOT_FOUND) && lost < MOST_LOST => {
                    lost += 1;
                    lock(&self.run).id = None;
                }
                done => return done,
            }
        }
    }

    async fn fetch(&self, id: Uuid, target: &CopyTarget, control: &CopyControl) -> Result<()> {
        let ordered = lock(&self.run).ordered.clone();
        let left: HashSet<_> = self.left().into_iter().collect();
        // An order that was placed anew is only for what is left.
        let before = count(self.items.len() - left.len());
        control.fetched.store(before, Ordering::Relaxed);
        control.made.store(before, Ordering::Relaxed);
        let mut wait = self.pace.first;
        let failed = loop {
            let progress = self.bridged(|| async { Ok(self.client.copies(id).await?) }).await?;
            let failed = progress.failed.len() + progress.failed_versions.len();
            let done = progress.made.saturating_add(count(failed));
            control.made.store(count(self.items.len()).min(before.saturating_add(done)), Ordering::Relaxed);
            if done >= progress.total {
                break progress;
            }
            tokio::time::sleep(wait).await;
            wait = self.pace.longest.min(wait * 3 / 2);
        };
        for (place, item) in (0..).zip(ordered) {
            if !left.contains(&item) {
                continue;
            }
            let version = item.version.map(|_| place);
            let is_there = version
                .map_or(!failed.failed.contains(&item.asset), |version| !failed.failed_versions.contains(&version));
            if is_there
                && let Some(file) = self.bridged(|| self.save_one(id, item.asset, version, target, control)).await?
            {
                lock(&self.run).saved.insert(item, file);
            }
            control.comes(None);
            control.fetched.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    /// `None` when the user does not see the asset any more. A `version` is told by its place in the order.
    async fn save_one(
        &self,
        id: Uuid,
        asset: Uuid,
        version: Option<u32>,
        target: &CopyTarget,
        control: &CopyControl,
    ) -> Result<Option<PathBuf>> {
        let response = match self.client.copy(id, asset, version).await {
            Ok(response) => response,
            Err(error) if error.code() == Some(code::ASSET_NOT_FOUND) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        // What a hotel's sign-in page answers is not the file.
        let Some(name) = response.headers().get(CONTENT_DISPOSITION).and_then(given_name) else {
            return Err(elea::Error::Malformed("no file for a copy".to_owned()).into());
        };
        let name = export::file_name(&name, &asset.to_string());
        control.comes(response.content_length());
        let (directory, name) = match target {
            CopyTarget::Folder(directory) => (directory.as_path(), free_name(directory, name, version)),
            CopyTarget::File(path) => self.chosen(path, &name).ok_or(Error::Unsupported)?,
        };
        let arrived = |bytes| {
            control.bytes.fetch_add(bytes, Ordering::Relaxed);
        };
        export::save_following(directory, &name, async { Ok(Download::Elea(response)) }, arrived).await.map(Some)
    }

    /// Where the copy the server calls `made` goes when the user chose `path` for it. A file never says it is another
    /// kind than it is.
    fn chosen<'a>(&self, path: &'a Path, made: &str) -> Option<(&'a Path, String)> {
        let (directory, chosen) = (path.parent()?, path.file_name()?.to_str()?);
        let Some((_, extension)) = made.rsplit_once('.') else { return Some((directory, chosen.to_owned())) };
        let ends_in = |other: &str| {
            chosen.rsplit_once('.').is_some_and(|(stem, last)| !stem.is_empty() && last.eq_ignore_ascii_case(other))
        };
        if ends_in(extension) {
            return Some((directory, chosen.to_owned()));
        }
        let suggested = self.file_name().and_then(|name| name.rsplit_once('.')).map(|(_, extension)| extension);
        let stem = match chosen.rsplit_once('.') {
            Some((stem, _)) if suggested.is_some_and(ends_in) => stem,
            _ => chosen,
        };
        Some((directory, format!("{stem}.{extension}")))
    }

    /// What `ask` gets, also when the server is out of reach for a moment, as between two networks.
    async fn bridged<T, F>(&self, ask: impl Fn() -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let mut since = None;
        let mut wait = self.pace.first;
        loop {
            match ask().await {
                Err(error) if is_out_of_reach(&error) => {
                    if since.get_or_insert_with(Instant::now).elapsed() >= self.pace.bridge {
                        return Err(error);
                    }
                }
                answer => return answer,
            }
            tokio::time::sleep(wait).await;
            wait = self.pace.longest.min(wait * 3 / 2);
        }
    }
}

/// Whether nothing or only what stands before the server answered.
fn is_out_of_reach(error: &Error) -> bool {
    match error {
        Error::Elea(elea::Error::Network(_)) => error.kind() == ErrorKind::Offline,
        Error::Elea(elea::Error::Api { status, code, .. }) => matches!(status, 502..=504) && code.is_empty(),
        _ => false,
    }
}

fn count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The name the server is going to give the copy.
fn name_of(asset: &elea_protocol::Asset, wish: &CopyWish, is_photo: bool) -> String {
    let primary = asset.resources.iter().find(|resource| resource.id == asset.primary_resource_id);
    let name = primary.and_then(|resource| resource.original_filename.as_deref()).unwrap_or_default();
    let name = export::file_name(name, &asset.id.to_string());
    let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, "mp4"));
    match wish.longest_side {
        Some(side) if is_photo => format!("{stem}-{side}.jpg"),
        None if is_photo => format!("{stem}.jpg"),
        Some(_) => format!("{stem}-light.mp4"),
        None => format!("{stem}.{extension}"),
    }
}

/// What to call a version in a folder: as the server does, or without its number where that is taken, or it would get
/// a second one.
fn free_name(directory: &Path, name: String, version: Option<u32>) -> String {
    let plain = version.zip(name.rsplit_once('.')).and_then(|(version, (stem, extension))| {
        let (stem, number) = stem.strip_suffix(')')?.rsplit_once(" (")?;
        // One that is higher is from the name of the photo.
        (2..=version + 1).contains(&number.parse().ok()?).then(|| format!("{stem}.{extension}"))
    });
    match plain {
        Some(plain) if directory.join(&name).exists() => plain,
        _ => name,
    }
}

/// The name for the file in a `Content-Disposition` header, as the server writes it.
fn given_name(header: &HeaderValue) -> Option<String> {
    let (_, encoded) = header.to_str().ok()?.split_once("filename*=UTF-8''")?;
    let encoded = encoded.split(';').next()?.trim();
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(if byte == b'%' { hex(rest.next()?)? * 16 + hex(rest.next()?)? } else { byte });
    }
    String::from_utf8(bytes).ok().filter(|name| !name.is_empty())
}

fn hex(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}

#[cfg(test)]
mod tests;
