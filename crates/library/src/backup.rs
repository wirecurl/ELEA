//! The backup of a phone. The app names the photos of the phone, reads their files and has the system send them, which
//! goes on while the app is closed; what is missing on the server and what an answer means is decided here.
//! `docs/uploads.md` describes the requests. Elea only.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use elea_protocol::{BackupReport, ErrorBody, ResourceRole, UploadCheck, UploadCheckItem, UploadFound, Uploaded};
use reqwest::header::AUTHORIZATION;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::backend::Backend;
use crate::elea::{self, Client};
use crate::{Error, Inner, Library, Result, expire, lock};

pub use record::Wish;
use record::{DELETED, FileRow, Pause, Record};

mod record;
#[cfg(test)]
mod tests;

const FILE_NAME: &str = "backup.sqlite3";
/// Larger files are announced first, so that one that is interrupted goes on where it was.
const SMALL: u64 = 32 << 20;
/// What a proxy with a limit of its own lets pass.
const PART: u64 = 32 << 20;
/// The most files the server is asked about at once.
const MAX_CHECK: usize = 200;
/// How long a report that says nothing new is good for. The server minds a phone that falls silent for days.
const REPORT_LASTS: Duration = Duration::from_secs(6 * 3600);
const ASSET_PAUSES: [Duration; 5] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(600),
    Duration::from_secs(3600),
    Duration::from_secs(6 * 3600),
];
const SERVER_PAUSES: [Duration; 4] =
    [Duration::from_secs(60), Duration::from_secs(300), Duration::from_secs(900), Duration::from_secs(3600)];

/// What the user wants of the backup of this phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct BackupSettings {
    pub on: bool,
    pub photos_over_mobile: bool,
    pub videos_over_mobile: bool,
    pub only_while_charging: bool,
    pub screenshots: bool,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            on: false,
            photos_over_mobile: false,
            videos_over_mobile: false,
            only_while_charging: false,
            screenshots: true,
        }
    }
}

/// A photo or video in the photo library of the phone. Times are in milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneAsset {
    pub local_id: String,
    pub is_video: bool,
    pub is_screenshot: bool,
    pub created: i64,
    pub modified: i64,
}

/// A file of a [`PhoneAsset`], such as the video of a Live Photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneFile {
    pub role: ResourceRole,
    pub name: String,
}

/// An asset that is not backed up as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingAsset {
    pub local_id: String,
    pub is_video: bool,
    /// The phone holds no original of it, so it has to come from iCloud first.
    pub is_in_cloud: bool,
    /// It came with many others, which only the app itself sends.
    pub is_backlog: bool,
}

/// A file the app has read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    pub local_id: String,
    pub role: ResourceRole,
    /// In lowercase hex.
    pub sha256: String,
    pub bytes: u64,
}

/// What is to happen with a [`ReadFile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing: the server has it, or it is left out.
    Done,
    Send(Upload),
    /// The server did not get to it; the asset comes again later.
    Later,
}

/// A request for the system to send, with a part of a file as its body.
#[derive(Clone, PartialEq, Eq)]
pub struct Upload {
    /// Names the file and the device it is sent for, for [`Backup::answered`]. The request may outlive both.
    pub id: String,
    pub method: &'static str,
    pub url: String,
    /// The token of the device is among them.
    pub headers: Vec<(&'static str, String)>,
    pub offset: u64,
    pub length: u64,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("id", &self.id)
            .field("method", &self.method)
            .field("url", &self.url)
            .field("offset", &self.offset)
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

/// What came back for an [`Upload`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    /// The `Retry-After` header, in seconds.
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

/// What sends new photos while the app is closed needs to know of the server.
#[derive(Clone, PartialEq, Eq)]
pub struct UploadAccess {
    /// Where files are sent to. `/check` behind it is where they are asked about.
    pub uploads: String,
    /// The `Authorization` header, with the token of the device.
    pub authorization: String,
}

impl std::fmt::Debug for UploadAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadAccess").field("uploads", &self.uploads).finish_non_exhaustive()
    }
}

/// A file the server refused, or that the user deleted there for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedFile {
    pub local_id: String,
    pub role: ResourceRole,
    pub name: String,
    /// The server's code, such as `unsupported_media`, or `deleted`.
    pub reason: String,
}

/// How far the backup is. Times are in milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupStatus {
    pub photos_left: u32,
    pub videos_left: u32,
    /// How many of those left are only in iCloud.
    pub in_cloud: u32,
    pub photos_backed_up: u32,
    pub videos_backed_up: u32,
    /// Files left out, with those the user deleted for good on the server.
    pub failed: u32,
    pub deleted: u32,
    /// When the server last had everything or took a file.
    pub succeeded: Option<i64>,
    /// Until when the server is left alone after it was away.
    pub away_until: Option<i64>,
    /// When the first of the assets is tried again that could not be read or sent.
    pub next_try: Option<i64>,
}

/// The backup of whoever is signed in. Every call blocks.
#[derive(Clone)]
pub struct Backup {
    inner: Arc<Inner>,
    record: Arc<Record>,
    client: Client,
    device: Uuid,
    /// The server let this install in when it was asked last.
    is_live: bool,
}

impl std::fmt::Debug for Backup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Backup").field("device", &self.device).finish_non_exhaustive()
    }
}

impl Library {
    /// The backup of this phone. Fails with [`Error::SignedOut`] when there is no account, and with
    /// [`Error::Unsupported`] for one on Immich.
    pub fn backup(&self) -> Result<Backup> {
        let session = self.session().ok_or(Error::SignedOut)?;
        let (Backend::Elea(client), Some(device)) = (session.backend, session.file.device_id) else {
            return Err(Error::Unsupported);
        };
        let opened = || {
            let record = self.inner.backup.record(&self.inner)?;
            record.belong_to(&session.file.user_id, device)?;
            Ok::<_, Error>(record)
        };
        let record = session.stay.keep(opened).ok_or(Error::SignedOut)??;
        Ok(Backup { inner: Arc::clone(&self.inner), record, client, device, is_live: !session.file.expired })
    }
}

/// The record, once somebody asked for the backup.
#[derive(Debug, Default)]
pub(crate) struct Held(Mutex<Option<Arc<Record>>>);

impl Held {
    fn record(&self, inner: &Inner) -> Result<Arc<Record>> {
        let mut held = lock(&self.0);
        if let Some(record) = held.as_ref() {
            return Ok(Arc::clone(record));
        }
        let record = Arc::new(Record::open(&inner.paths.data.join(FILE_NAME))?);
        *held = Some(Arc::clone(&record));
        Ok(record)
    }
}

/// Forgets what was backed up, for the account is gone.
pub(crate) fn forget(inner: &Inner) -> Result<()> {
    if inner.paths.data.join(FILE_NAME).exists() { inner.backup.record(inner)?.clear() } else { Ok(()) }
}

impl Backup {
    pub fn settings(&self) -> Result<BackupSettings> {
        self.record.settings()
    }

    pub fn set_settings(&self, settings: BackupSettings) -> Result<()> {
        self.record.set_settings(settings)
    }

    /// Up to where the app looked at the photo library, as [`Backup::update`] was told; `None` before the first time.
    pub fn seen(&self) -> Result<Option<Vec<u8>>> {
        self.record.seen()
    }

    /// Takes in all that is in the photo library, up to where it is `seen`.
    pub fn replace(&self, assets: &[PhoneAsset], seen: &[u8]) -> Result<()> {
        self.record.replace(assets, seen, now())
    }

    /// Takes in what is new or changed in the photo library since it was seen last, and the ids of what is `gone`.
    pub fn update(&self, assets: &[PhoneAsset], gone: &[String], seen: &[u8]) -> Result<()> {
        self.record.update(assets, gone, seen, now())
    }

    /// The next assets to back up, the latest arrivals first. None while the server is to be left alone.
    pub fn next(&self, wish: Wish, limit: u32) -> Result<Vec<WaitingAsset>> {
        let now = now();
        if !self.is_live || self.record.pause()?.until > now {
            return Ok(Vec::new());
        }
        self.record.next(self.record.settings()?, wish, limit, now)
    }

    /// Takes the files an asset has and returns the roles of those the app is to read.
    pub fn list(&self, local_id: &str, files: &[PhoneFile]) -> Result<Vec<ResourceRole>> {
        self.record.list(local_id, files)
    }

    /// Asks the server about the originals of these assets that nobody has read, after [`Backup::list`]: those that were
    /// sent while the app was closed need not be read any more. An older server does not say what it has.
    pub fn recognise(&self, local_ids: &[String]) -> Result<()> {
        for files in self.record.unread(local_ids)?.chunks(MAX_CHECK) {
            let items = files.iter().map(|file| UploadCheckItem {
                local_id: file.local_id.clone(),
                role: file.role,
                sha256: None,
            });
            let check = UploadCheck { items: items.collect() };
            for (file, answer) in files.iter().zip(self.told(self.block_on(self.client.check_uploads(&check)))?) {
                if let Some(sha256) = answer.sha256 {
                    self.record.recognised(file.key, &sha256, now())?;
                }
            }
        }
        Ok(())
    }

    /// What sends new photos while the app is closed needs to know.
    #[must_use]
    pub fn access(&self) -> UploadAccess {
        UploadAccess { uploads: self.client.address("uploads"), authorization: self.client.bearer() }
    }

    /// The original is only in iCloud. The asset comes again when [`Wish::in_cloud`] asks for such.
    pub fn is_in_cloud(&self, local_id: &str) -> Result<()> {
        self.record.set_in_cloud(local_id, true)
    }

    /// The asset is not in the photo library any more.
    pub fn is_gone(&self, local_id: &str) -> Result<()> {
        self.record.gone(local_id)
    }

    /// A file of the asset could not be read; it is tried again later.
    pub fn is_unreadable(&self, local_id: &str) -> Result<()> {
        self.rest(local_id)
    }

    /// Begins a run, before anything is read: tells the server that this phone backs up, which also finds out whether it
    /// is there, and asks it about files that were read before the phone signed in anew, so that those it has are not
    /// read again.
    pub fn begin(&self) -> Result<()> {
        self.tell(&self.standing()?)?;
        loop {
            let rows = self.record.unasked(MAX_CHECK)?;
            if rows.is_empty() {
                return Ok(());
            }
            self.check(&rows.iter().collect::<Vec<_>>())?;
        }
    }

    /// Asks the server about files that were read. The verdicts are in the same order. What is to be sent counts as on
    /// its way until [`Backup::answered`].
    pub fn offer(&self, files: &[ReadFile]) -> Result<Vec<Verdict>> {
        let rows = files.iter().map(|file| self.record.read(file)).collect::<Result<Vec<_>>>()?;
        let mut verdicts = vec![Verdict::Done; files.len()];
        let listed: Vec<_> = rows.iter().enumerate().filter_map(|(at, row)| Some((at, row.as_ref()?))).collect();
        let mut missing = Vec::new();
        for part in listed.chunks(MAX_CHECK) {
            let is_missing = self.check(&part.iter().map(|(_, row)| *row).collect::<Vec<_>>())?;
            missing.extend(part.iter().zip(is_missing).filter(|(_, is_missing)| *is_missing).map(|(at, _)| *at));
        }
        for (at, row) in missing {
            verdicts[at] = match self.request(row) {
                // The server is left alone then, but what was begun before goes on all the same.
                Err(Error::Elea(_)) => Verdict::Later,
                verdict => verdict?,
            };
            if verdicts[at] == Verdict::Later {
                self.rest(&row.local_id)?;
            }
        }
        Ok(verdicts)
    }

    /// Asks the server about files, at most [`MAX_CHECK`], and notes those it has and those that were deleted for good.
    /// Returns for each whether it is to be sent.
    fn check(&self, rows: &[&FileRow]) -> Result<Vec<bool>> {
        let items = rows.iter().map(|row| UploadCheckItem {
            local_id: row.local_id.clone(),
            role: row.role,
            sha256: Some(row.sha256.clone()),
        });
        let check = UploadCheck { items: items.collect() };
        let answers = self.told(self.block_on(self.client.check_uploads(&check)))?;
        self.record.set_asked(rows.iter().map(|row| row.key))?;
        let mut is_missing = Vec::with_capacity(rows.len());
        for (row, answer) in rows.iter().zip(answers) {
            is_missing.push(if answer.found == Some(UploadFound::Sha256) {
                self.record.uploaded(row, now())?;
                false
            } else if answer.deleted && !row.is_wanted {
                self.record.failed(row.key, DELETED)?;
                false
            } else {
                true
            });
        }
        Ok(is_missing)
    }

    /// The request for a file the server lacks.
    fn request(&self, row: &FileRow) -> Result<Verdict> {
        let request = if row.bytes <= SMALL { Ok(self.whole(row)) } else { self.resume(row) };
        match request {
            Err(Error::Elea(error)) if is_lasting(&error) => {
                self.record.failed(row.key, &reason(&error))?;
                Ok(Verdict::Done)
            }
            request => {
                let upload = self.told(request)?;
                self.record.set_sending(row.key, true)?;
                Ok(Verdict::Send(upload))
            }
        }
    }

    /// Takes the answer to an [`Upload`], or `None` when the system gave it up without one. The next request of the
    /// file, if it goes on; otherwise it is on the server, refused, or comes again later, and what was read of it can go.
    pub fn answered(&self, id: &str, answer: Option<&Answer>) -> Result<Option<Upload>> {
        let Some(key) = self.key(id) else { return Ok(None) };
        let Some(row) = self.record.file(key)? else { return Ok(None) };
        match self.take(&row, answer) {
            Err(Error::Elea(_)) => {
                self.record.set_sending(key, false)?;
                self.rest(&row.local_id)?;
                Ok(None)
            }
            taken => taken,
        }
    }

    fn take(&self, row: &FileRow, answer: Option<&Answer>) -> Result<Option<Upload>> {
        let Some(answer) = answer else { return self.go_on(row).map(Some) };
        if (200..300).contains(&answer.status) {
            if serde_json::from_slice::<Uploaded>(&answer.body).is_ok() {
                self.record.uploaded(row, now())?;
                return Ok(None);
            }
            return self.go_on(row).map(Some);
        }
        let code = serde_json::from_slice::<ErrorBody>(&answer.body).map(|body| body.error).unwrap_or_default();
        let is_begun = row.upload_id.is_some();
        match answer.status {
            429 | 507 => {
                self.is_away(answer.retry_after.map(Duration::from_secs))?;
                Err(refusal(answer.status, code).into())
            }
            // Not the server but something before it, which takes no more at once.
            413 if code.is_empty() && is_begun && self.record.part()?.is_none() => {
                self.record.set_part(PART)?;
                self.told(self.resume(row)).map(Some)
            }
            _ if is_begun && is_passing(&code) => self.go_on(row).map(Some),
            // That of the token this was sent with may be of an earlier sign-in, so it says nothing about this one.
            _ => {
                let refusal = refusal(answer.status, code);
                if !is_lasting(&refusal) {
                    return Err(refusal.into());
                }
                self.record.failed(row.key, &reason(&refusal))?;
                Ok(None)
            }
        }
    }

    /// The next request for a file whose last one did not finish it. Only a large file goes on, and only while each
    /// request brings some of it over: one that breaks off at the same place again and again would keep the phone awake.
    fn go_on(&self, row: &FileRow) -> Result<Upload> {
        let stuck = || elea::Error::Malformed("the upload did not get on".to_owned());
        if row.upload_id.is_none() {
            return Err(stuck().into());
        }
        let upload = self.told(self.resume(row))?;
        if row.part_from.is_some_and(|before| upload.offset <= before) { Err(stuck().into()) } else { Ok(upload) }
    }

    /// The request that sends what the server lacks of a large file. If all of it arrived and only the answer got lost,
    /// it has no bytes and asks for that.
    fn resume(&self, row: &FileRow) -> Result<Upload> {
        if let Some(id) = row.upload_id
            && let Some(offset) = self.block_on(self.client.upload_offset(id))?
            && offset <= row.bytes
        {
            return self.part(row, id, offset);
        }
        let id = self.block_on(self.client.create_upload(facts(row), row.bytes))?;
        self.record.set_upload(row.key, id)?;
        self.part(row, id, 0)
    }

    fn whole(&self, row: &FileRow) -> Upload {
        let mut headers = facts(row);
        headers.push((AUTHORIZATION.as_str(), self.client.bearer()));
        headers.push(("content-type", "application/octet-stream".to_owned()));
        let url = self.client.address("uploads");
        Upload { id: self.id(row.key), method: "POST", url, headers, offset: 0, length: row.bytes }
    }

    fn part(&self, row: &FileRow, id: Uuid, offset: u64) -> Result<Upload> {
        let left = row.bytes - offset;
        let length = self.record.part()?.map_or(left, |part| part.min(left));
        let headers = vec![
            (AUTHORIZATION.as_str(), self.client.bearer()),
            ("content-type", "application/partial-upload".to_owned()),
            ("upload-offset", offset.to_string()),
            ("upload-complete", if length == left { "?1" } else { "?0" }.to_owned()),
        ];
        let url = self.client.address(&format!("uploads/{id}"));
        self.record.set_part_from(row.key, offset)?;
        Ok(Upload { id: self.id(row.key), method: "PATCH", url, headers, offset, length })
    }

    fn id(&self, key: i64) -> String {
        format!("{}/{key}", self.device)
    }

    /// The file an [`Upload::id`] names, unless it is of another sign-in.
    fn key(&self, id: &str) -> Option<i64> {
        let (device, key) = id.split_once('/')?;
        (Uuid::parse_str(device) == Ok(self.device)).then(|| key.parse().ok())?
    }

    /// Takes back every file from the system but those of the uploads with these ids, which are still on their way
    /// there. Returns the ids of those that are of no use any more.
    pub fn keep_sending(&self, ids: &[String]) -> Result<Vec<String>> {
        let mut keys = Vec::new();
        let mut useless = Vec::new();
        for id in ids {
            match self.key(id) {
                Some(key) if self.record.file(key)?.is_some() => keys.push(key),
                _ => useless.push(id.clone()),
            }
        }
        self.record.keep_sending(&keys)?;
        Ok(useless)
    }

    pub fn status(&self) -> Result<BackupStatus> {
        let (settings, now) = (self.record.settings()?, now());
        let counts = self.record.counts(settings)?;
        let until = self.record.pause()?.until;
        Ok(BackupStatus {
            photos_left: counts.photos_left,
            videos_left: counts.videos_left,
            in_cloud: counts.in_cloud,
            photos_backed_up: counts.photos_backed_up,
            videos_backed_up: counts.videos_backed_up,
            failed: counts.failed,
            deleted: counts.deleted,
            succeeded: self.record.succeeded()?,
            away_until: (until > now).then_some(until),
            next_try: self.record.next_due(settings, now)?,
        })
    }

    pub fn failures(&self) -> Result<Vec<FailedFile>> {
        self.record.failures(self.record.settings()?)
    }

    /// Sends the files of an asset again although the server refused them, or all it refused.
    pub fn retry(&self, local_id: Option<&str>) -> Result<()> {
        self.record.retry(local_id)
    }

    /// Lifts every rest, for the user wants it to go on now.
    pub fn wake(&self) -> Result<()> {
        self.record.wake()
    }

    /// Tells the server how far the backup is, unless it heard the same not long ago. By that it also knows that this
    /// phone still backs up.
    pub fn report(&self) -> Result<()> {
        if !self.is_live || !self.record.settings()?.on {
            return Ok(());
        }
        let report = self.standing()?;
        let is_known = self
            .record
            .reported()?
            .is_some_and(|(told, at)| told == report && (at..at.saturating_add(millis(REPORT_LASTS))).contains(&now()));
        if is_known { Ok(()) } else { self.tell(&report) }
    }

    fn standing(&self) -> Result<BackupReport> {
        let counts = self.record.counts(self.record.settings()?)?;
        let waiting = counts.photos_left + counts.videos_left;
        if waiting == 0 {
            self.record.set_succeeded(now())?;
        }
        Ok(BackupReport { waiting, failed: counts.failed - counts.deleted, left_out: counts.deleted })
    }

    fn tell(&self, report: &BackupReport) -> Result<()> {
        let answer = self.told(self.block_on(self.client.report_backup(report)))?;
        self.record.set_reported(report, now())?;
        self.record.redo_deleted(answer.deleted_files_forgotten_at.map(time::OffsetDateTime::unix_timestamp))
    }

    fn block_on<T>(&self, answer: impl Future<Output = std::result::Result<T, elea::Error>>) -> Result<T> {
        Ok(self.inner.runtime.block_on(answer)?)
    }

    /// Passes on what came of a question to the server. Whatever went wrong, it is left alone for a while, so that the
    /// phone does not ask it over and over.
    fn told<T>(&self, answer: Result<T>) -> Result<T> {
        if let Err(Error::Elea(error)) = &answer {
            match error {
                elea::Error::SignedOut => expire(&self.inner, &self.client),
                _ => self.is_away(None)?,
            }
        }
        answer
    }

    fn is_away(&self, asked: Option<Duration>) -> Result<()> {
        let failures = self.record.pause()?.failures.saturating_add(1);
        let pause = pause(&SERVER_PAUSES, failures - 1).max(asked.unwrap_or_default());
        self.record.set_pause(Pause { failures, until: now().saturating_add(millis(pause)) })
    }

    fn rest(&self, local_id: &str) -> Result<()> {
        self.record.defer(local_id, |attempts| now().saturating_add(millis(pause(&ASSET_PAUSES, attempts))))
    }
}

/// What the server learns of a file beside its bytes.
fn facts(row: &FileRow) -> Vec<(&'static str, String)> {
    let mut facts = vec![
        ("elea-resource-role", role_name(row.role)),
        ("elea-local-id", row.local_id.clone()),
        ("elea-filename", percent_encoded(&row.name)),
    ];
    if let Ok(created) = jiff::Timestamp::from_millisecond(row.created) {
        facts.push(("elea-created", created.to_string()));
    }
    // Of the others the server finds out in the file.
    if row.is_screenshot {
        facts.push(("elea-camera-photo", "?0".to_owned()));
    }
    facts
}

fn role_name(role: ResourceRole) -> String {
    match serde_json::to_value(role) {
        Ok(serde_json::Value::String(name)) => name,
        _ => unreachable!("a role is a word"),
    }
}

/// UTF-8 with only those characters left that a header may carry as they are.
fn percent_encoded(text: &str) -> String {
    use std::fmt::Write;
    text.bytes().fold(String::with_capacity(text.len()), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

fn refusal(status: u16, code: String) -> elea::Error {
    elea::Error::Api { status, code, message: String::new(), asset_ids: Vec::new() }
}

fn reason(error: &elea::Error) -> String {
    match error {
        elea::Error::Api { status, code, .. } if code.is_empty() => format!("http_{status}"),
        elea::Error::Api { code, .. } => code.clone(),
        _ => unreachable!("only an answer lasts"),
    }
}

/// Whether sending the same file again would only repeat the refusal. An answer without a code is none of the
/// server's, so only a limit of what stands before it lasts.
fn is_lasting(error: &elea::Error) -> bool {
    match error {
        elea::Error::Api { status: 413, .. } => true,
        elea::Error::Api { status, code, .. } => {
            !code.is_empty()
                && (400..500).contains(status)
                && !matches!(status, 401 | 408 | 425 | 429)
                && !is_passing(code)
        }
        _ => false,
    }
}

/// What a resumable upload answers when it was interrupted; asked where it stands, it goes on.
fn is_passing(code: &str) -> bool {
    matches!(code, "upload_superseded" | "upload_not_found" | "upload_offset_mismatch" | "invalid_request")
}

fn pause(pauses: &[Duration], tries: u32) -> Duration {
    let last = pauses.len() - 1;
    pauses[usize::try_from(tries).unwrap_or(last).min(last)]
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
