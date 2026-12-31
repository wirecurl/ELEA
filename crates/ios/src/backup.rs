use std::collections::HashMap;
use std::sync::Arc;

use elea_library::{Backup, Library, ResourceRole};

use crate::{Engine, Problem};

/// What the user wants of the backup of this phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct BackupSettings {
    pub is_on: bool,
    pub photos_over_mobile: bool,
    pub videos_over_mobile: bool,
    pub only_while_charging: bool,
    pub screenshots: bool,
}

impl From<elea_library::BackupSettings> for BackupSettings {
    fn from(settings: elea_library::BackupSettings) -> Self {
        Self {
            is_on: settings.on,
            photos_over_mobile: settings.photos_over_mobile,
            videos_over_mobile: settings.videos_over_mobile,
            only_while_charging: settings.only_while_charging,
            screenshots: settings.screenshots,
        }
    }
}

impl From<BackupSettings> for elea_library::BackupSettings {
    fn from(settings: BackupSettings) -> Self {
        Self {
            on: settings.is_on,
            photos_over_mobile: settings.photos_over_mobile,
            videos_over_mobile: settings.videos_over_mobile,
            only_while_charging: settings.only_while_charging,
            screenshots: settings.screenshots,
        }
    }
}

/// A photo or video in the photo library of the phone. Times are in milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneAsset {
    pub local_id: String,
    pub is_video: bool,
    pub is_screenshot: bool,
    pub created: i64,
    pub modified: i64,
}

impl From<PhoneAsset> for elea_library::PhoneAsset {
    fn from(PhoneAsset { local_id, is_video, is_screenshot, created, modified }: PhoneAsset) -> Self {
        Self { local_id, is_video, is_screenshot, created, modified }
    }
}

/// What a file is to its asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FileRole {
    Photo,
    Video,
    /// The RAW of a RAW and JPEG pair.
    AlternatePhoto,
    /// The video of a Live Photo.
    PairedVideo,
    FullSizePhoto,
    FullSizeVideo,
    FullSizePairedVideo,
}

impl From<FileRole> for ResourceRole {
    fn from(role: FileRole) -> Self {
        match role {
            FileRole::Photo => Self::Photo,
            FileRole::Video => Self::Video,
            FileRole::AlternatePhoto => Self::AlternatePhoto,
            FileRole::PairedVideo => Self::PairedVideo,
            FileRole::FullSizePhoto => Self::FullSizePhoto,
            FileRole::FullSizeVideo => Self::FullSizeVideo,
            FileRole::FullSizePairedVideo => Self::FullSizePairedVideo,
        }
    }
}

/// The role as Swift knows it; the record holds none but those Swift named.
fn told(role: ResourceRole) -> Option<FileRole> {
    Some(match role {
        ResourceRole::Photo => FileRole::Photo,
        ResourceRole::Video => FileRole::Video,
        ResourceRole::AlternatePhoto => FileRole::AlternatePhoto,
        ResourceRole::PairedVideo => FileRole::PairedVideo,
        ResourceRole::FullSizePhoto => FileRole::FullSizePhoto,
        ResourceRole::FullSizeVideo => FileRole::FullSizeVideo,
        ResourceRole::FullSizePairedVideo => FileRole::FullSizePairedVideo,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneFile {
    pub role: FileRole,
    pub name: String,
}

/// Which assets may go now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct Wish {
    pub photos: bool,
    pub videos: bool,
    /// Also those whose originals have to come from iCloud first.
    pub in_cloud: bool,
    /// Also those that came with many others, as all that were there when the backup was turned on.
    pub backlog: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WaitingAsset {
    pub local_id: String,
    pub is_video: bool,
    /// The phone holds no original of it.
    pub is_in_cloud: bool,
    /// It came with many others, which only the app itself sends.
    pub is_backlog: bool,
}

/// A file the app has read, with its SHA-256 in lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReadFile {
    pub local_id: String,
    pub role: FileRole,
    pub sha256: String,
    pub bytes: u64,
}

impl From<ReadFile> for elea_library::ReadFile {
    fn from(ReadFile { local_id, role, sha256, bytes }: ReadFile) -> Self {
        Self { local_id, role: role.into(), sha256, bytes }
    }
}

/// What is to happen with a [`ReadFile`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Verdict {
    /// The server has it, or it is left out.
    Done,
    Send {
        upload: Upload,
    },
    /// The server did not get to it; the asset comes again.
    Later,
}

/// A request for the system to send, with `length` bytes of the file from `offset` as its body.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Upload {
    /// Names the file, also to a later launch of the app.
    pub id: String,
    pub method: String,
    pub url: String,
    /// The token of the device is among them.
    pub headers: HashMap<String, String>,
    pub offset: u64,
    pub length: u64,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload").field("id", &self.id).field("url", &self.url).finish_non_exhaustive()
    }
}

impl From<elea_library::Upload> for Upload {
    fn from(upload: elea_library::Upload) -> Self {
        Self {
            id: upload.id,
            method: upload.method.to_owned(),
            url: upload.url,
            headers: upload.headers.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(),
            offset: upload.offset,
            length: upload.length,
        }
    }
}

/// What came back for an [`Upload`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Answer {
    pub status: u16,
    /// The seconds in the `Retry-After` header.
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

impl From<Answer> for elea_library::Answer {
    fn from(Answer { status, retry_after, body }: Answer) -> Self {
        Self { status, retry_after, body }
    }
}

/// What sends new photos while the app is closed needs to know of the server.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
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
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FailedFile {
    pub local_id: String,
    pub role: FileRole,
    pub name: String,
    /// The server's code, or `deleted`.
    pub reason: String,
}

/// How far the backup is. Times are in milliseconds since 1970.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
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

impl From<elea_library::BackupStatus> for BackupStatus {
    fn from(status: elea_library::BackupStatus) -> Self {
        Self {
            photos_left: status.photos_left,
            videos_left: status.videos_left,
            in_cloud: status.in_cloud,
            photos_backed_up: status.photos_backed_up,
            videos_backed_up: status.videos_backed_up,
            failed: status.failed,
            deleted: status.deleted,
            succeeded: status.succeeded,
            away_until: status.away_until,
            next_try: status.next_try,
        }
    }
}

/// The backup of this phone for whoever is signed in. The app names the photos and reads their files, the system sends
/// them, and what is missing is known here. Without an account everything fails with [`Problem::Expired`].
#[derive(Debug, uniffi::Object)]
pub struct PhoneBackup {
    library: Arc<Library>,
}

impl PhoneBackup {
    fn ask<T>(&self, question: impl FnOnce(&Backup) -> elea_library::Result<T>) -> Result<T, Problem> {
        self.library.backup().and_then(|backup| question(&backup)).map_err(|error| {
            if matches!(error, elea_library::Error::SignedOut) {
                return Problem::Expired;
            }
            let server = self.library.account().map(|account| account.server).unwrap_or_default();
            Problem::of(&error, &server)
        })
    }
}

#[uniffi::export]
impl Engine {
    /// The backup of this phone, whoever signs in.
    #[must_use]
    pub fn backup(&self) -> PhoneBackup {
        PhoneBackup { library: Arc::clone(&self.library) }
    }
}

#[uniffi::export]
impl PhoneBackup {
    pub fn settings(&self) -> Result<BackupSettings, Problem> {
        self.ask(Backup::settings).map(BackupSettings::from)
    }

    pub fn set_settings(&self, settings: BackupSettings) -> Result<(), Problem> {
        self.ask(|backup| backup.set_settings(settings.into()))
    }

    /// Up to where the app looked at the photo library; nothing before the first time.
    pub fn seen(&self) -> Result<Option<Vec<u8>>, Problem> {
        self.ask(Backup::seen)
    }

    /// Takes in all that is in the photo library, up to where it is `seen`.
    pub fn replace(&self, assets: Vec<PhoneAsset>, seen: Vec<u8>) -> Result<(), Problem> {
        let assets: Vec<_> = assets.into_iter().map(Into::into).collect();
        self.ask(|backup| backup.replace(&assets, &seen))
    }

    /// Takes in what is new or changed in the photo library since it was seen last, and the ids of what is `gone`.
    pub fn update(&self, assets: Vec<PhoneAsset>, gone: Vec<String>, seen: Vec<u8>) -> Result<(), Problem> {
        let assets: Vec<_> = assets.into_iter().map(Into::into).collect();
        self.ask(|backup| backup.update(&assets, &gone, &seen))
    }

    /// The next assets to back up, the latest arrivals first. None while the server is to be left alone.
    pub fn next(&self, wish: Wish, limit: u32) -> Result<Vec<WaitingAsset>, Problem> {
        let Wish { photos, videos, in_cloud, backlog } = wish;
        let assets = self.ask(|backup| backup.next(elea_library::Wish { photos, videos, in_cloud, backlog }, limit))?;
        let waiting = assets.into_iter().map(|asset| WaitingAsset {
            local_id: asset.local_id,
            is_video: asset.is_video,
            is_in_cloud: asset.is_in_cloud,
            is_backlog: asset.is_backlog,
        });
        Ok(waiting.collect())
    }

    /// Begins a run, before anything is read: finds out whether the server is there, and which files it has already.
    pub fn begin(&self) -> Result<(), Problem> {
        self.ask(Backup::begin)
    }

    /// Takes the files an asset has and returns the roles of those to read.
    pub fn list(&self, local_id: String, files: Vec<PhoneFile>) -> Result<Vec<FileRole>, Problem> {
        let files: Vec<_> = files
            .into_iter()
            .map(|PhoneFile { role, name }| elea_library::PhoneFile { role: role.into(), name })
            .collect();
        Ok(self.ask(|backup| backup.list(&local_id, &files))?.into_iter().filter_map(told).collect())
    }

    /// Finds out which files of these assets, once they are listed, were sent while the app was closed. They need not be
    /// read any more.
    pub fn recognise(&self, local_ids: Vec<String>) -> Result<(), Problem> {
        self.ask(|backup| backup.recognise(&local_ids))
    }

    /// What sends new photos while the app is closed needs to know.
    pub fn access(&self) -> Result<UploadAccess, Problem> {
        let elea_library::UploadAccess { uploads, authorization } = self.ask(|backup| Ok(backup.access()))?;
        Ok(UploadAccess { uploads, authorization })
    }

    /// The original of the asset is only in iCloud.
    pub fn is_in_cloud(&self, local_id: String) -> Result<(), Problem> {
        self.ask(|backup| backup.is_in_cloud(&local_id))
    }

    /// The asset is not in the photo library any more.
    pub fn is_gone(&self, local_id: String) -> Result<(), Problem> {
        self.ask(|backup| backup.is_gone(&local_id))
    }

    /// A file of the asset could not be read; it comes again later.
    pub fn is_unreadable(&self, local_id: String) -> Result<(), Problem> {
        self.ask(|backup| backup.is_unreadable(&local_id))
    }

    /// What is to happen with files that were read, in the same order.
    pub fn offer(&self, files: Vec<ReadFile>) -> Result<Vec<Verdict>, Problem> {
        let files: Vec<_> = files.into_iter().map(Into::into).collect();
        let verdicts = self.ask(|backup| backup.offer(&files))?.into_iter().map(|verdict| match verdict {
            elea_library::Verdict::Done => Verdict::Done,
            elea_library::Verdict::Send(upload) => Verdict::Send { upload: upload.into() },
            elea_library::Verdict::Later => Verdict::Later,
        });
        Ok(verdicts.collect())
    }

    /// Takes the answer to an upload, or nothing when the system gave it up without one. Returns the next request for
    /// the file if it goes on; otherwise what was read of it can go.
    pub fn answered(&self, id: String, answer: Option<Answer>) -> Result<Option<Upload>, Problem> {
        let answer = answer.map(Into::into);
        Ok(self.ask(|backup| backup.answered(&id, answer.as_ref()))?.map(Upload::from))
    }

    /// Takes back every file but those the system says it is still sending. Returns the ids that are of no use any more.
    pub fn keep_sending(&self, ids: Vec<String>) -> Result<Vec<String>, Problem> {
        self.ask(|backup| backup.keep_sending(&ids))
    }

    pub fn status(&self) -> Result<BackupStatus, Problem> {
        self.ask(Backup::status).map(BackupStatus::from)
    }

    pub fn failures(&self) -> Result<Vec<FailedFile>, Problem> {
        let failures = self.ask(Backup::failures)?.into_iter().filter_map(|file| {
            Some(FailedFile { local_id: file.local_id, role: told(file.role)?, name: file.name, reason: file.reason })
        });
        Ok(failures.collect())
    }

    /// Sends the files of an asset again although the server refused them, or all it refused.
    pub fn retry(&self, local_id: Option<String>) -> Result<(), Problem> {
        self.ask(|backup| backup.retry(local_id.as_deref()))
    }

    /// Lifts every rest, for the user wants it to go on now.
    pub fn wake(&self) -> Result<(), Problem> {
        self.ask(Backup::wake)
    }

    /// Tells the server how far the backup is, unless it knows.
    pub fn report(&self) -> Result<(), Problem> {
        self.ask(Backup::report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_role_comes_back_as_it_went() {
        for role in [
            FileRole::Photo,
            FileRole::Video,
            FileRole::AlternatePhoto,
            FileRole::PairedVideo,
            FileRole::FullSizePhoto,
            FileRole::FullSizeVideo,
            FileRole::FullSizePairedVideo,
        ] {
            assert_eq!(told(role.into()), Some(role));
        }
        assert_eq!(told(ResourceRole::Sidecar), None);
    }
}
