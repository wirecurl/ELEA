//! What of the phone is backed up, kept in SQLite beside the store, which can be rebuilt from the server and this not.

use std::path::Path;
use std::sync::Mutex;

use elea_protocol::{BackupReport, ResourceRole};
use rusqlite::types::{Assign, FromSql, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction, params};
use uuid::Uuid;

use super::{BackupSettings, FailedFile, PhoneAsset, PhoneFile, ReadFile, WaitingAsset};
use crate::error::Result;
use crate::lock;

/// The reason of a file that is left out because the user deleted it for good on the server.
pub(super) const DELETED: &str = "deleted";

/// What each version of the record adds. One that was released never changes.
const VERSIONS: [&str; 1] = [r"
    CREATE TABLE meta (name TEXT PRIMARY KEY, value ANY NOT NULL) STRICT, WITHOUT ROWID;
    CREATE TABLE assets (
        key INTEGER PRIMARY KEY,
        local_id TEXT NOT NULL UNIQUE,
        is_video INTEGER NOT NULL,
        is_screenshot INTEGER NOT NULL,
        created INTEGER NOT NULL,
        modified INTEGER NOT NULL,
        arrived INTEGER NOT NULL,
        is_present INTEGER NOT NULL DEFAULT 1,
        -- It came with so many others that they are better sent while the phone charges.
        is_backlog INTEGER NOT NULL DEFAULT 0,
        -- The change up to which its files were named, and the one up to which all of them were dealt with.
        listed INTEGER,
        settled INTEGER,
        is_in_cloud INTEGER NOT NULL DEFAULT 0,
        attempts INTEGER NOT NULL DEFAULT 0,
        not_before INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    CREATE INDEX assets_by_arrival ON assets (arrived DESC, created DESC);
    -- An upload outlives the app and names its file by this key, which therefore is never given twice.
    CREATE TABLE files (
        key INTEGER PRIMARY KEY AUTOINCREMENT,
        asset INTEGER NOT NULL REFERENCES assets (key) ON DELETE CASCADE,
        role TEXT NOT NULL,
        name TEXT NOT NULL,
        sha256 TEXT,
        bytes INTEGER NOT NULL DEFAULT 0,
        read_at INTEGER,
        uploaded TEXT,
        -- Whether the server was asked for these bytes since this phone signed in.
        is_asked INTEGER NOT NULL DEFAULT 0,
        upload_id TEXT,
        -- Where the last request for a part of it began.
        part_from INTEGER,
        is_sending INTEGER NOT NULL DEFAULT 0,
        is_wanted INTEGER NOT NULL DEFAULT 0,
        failure TEXT,
        UNIQUE (asset, role)
    ) STRICT;
"];

/// More than so many new assets at once are a backlog, as when the backup is turned on.
const BACKLOG: i64 = 200;
/// Assets the settings take. Needs [`BackupSettings::screenshots`] as `:screenshots`.
const TAKEN: &str = "a.is_present AND (NOT a.is_screenshot OR :screenshots)";
const PENDING: &str = "a.settled IS NOT a.modified";
const RETRY: &str = "settled = NULL, attempts = 0, not_before = 0";

/// A file and what the server is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileRow {
    pub key: i64,
    pub local_id: String,
    pub role: ResourceRole,
    pub name: String,
    /// When its asset was made, in milliseconds since 1970.
    pub created: i64,
    pub is_screenshot: bool,
    pub sha256: String,
    pub bytes: u64,
    pub upload_id: Option<Uuid>,
    /// Where the last request for a part of it began.
    pub part_from: Option<u64>,
    /// The user asked for it after it was left out as deleted for good on the server.
    pub is_wanted: bool,
}

/// A file of which only is known that it is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnreadFile {
    pub key: i64,
    pub local_id: String,
    pub role: ResourceRole,
}

/// How the last tries went, kept so that the next process does not start over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Pause {
    /// How often in a row the server was away.
    pub failures: u32,
    /// Until when it is left alone.
    pub until: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub photos_left: u32,
    pub videos_left: u32,
    /// How many of those left are only in iCloud.
    pub in_cloud: u32,
    pub photos_backed_up: u32,
    pub videos_backed_up: u32,
    /// Files the server refused, those deleted for good included.
    pub failed: u32,
    pub deleted: u32,
}

/// Every call blocks and is safe from any thread.
#[derive(Debug)]
pub(super) struct Record(Mutex<Connection>);

impl Record {
    pub fn open(path: &Path) -> Result<Self> {
        let mut connection = Connection::open(path)?;
        connection.execute_batch(
            // What a user leaves behind must not linger in free pages.
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON;",
        )?;
        let current: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        for (number, version) in (1_i64..).zip(VERSIONS).skip_while(|(number, _)| *number <= current) {
            let transaction = connection.transaction()?;
            transaction.execute_batch(version)?;
            transaction.pragma_update(None, "user_version", number)?;
            transaction.commit()?;
        }
        Ok(Self(Mutex::new(connection)))
    }

    /// Forgets everything, the settings included.
    pub fn clear(&self) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        clear(&transaction)?;
        transaction.commit()?;
        Ok(connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?)
    }

    /// Makes this the record of `user`, signed in as `device`. Of anyone else it forgets everything. What an earlier
    /// sign-in uploaded the server knows under another device, so that is asked about again; hashes stay valid.
    pub fn belong_to(&self, user: &str, device: Uuid) -> Result<()> {
        let mut connection = lock(&self.0);
        let device = device.to_string();
        let is_same_user = value::<String>(&connection, "user")?.as_deref() == Some(user);
        if is_same_user && value::<String>(&connection, "device")?.as_ref() == Some(&device) {
            return Ok(());
        }
        let transaction = connection.transaction()?;
        if !is_same_user {
            clear(&transaction)?;
        }
        transaction.execute(
            "UPDATE files SET uploaded = NULL, is_asked = 0, upload_id = NULL, part_from = NULL, is_sending = 0,
                 is_wanted = 0, failure = NULL",
            [],
        )?;
        transaction.execute(&format!("UPDATE assets SET {RETRY}"), [])?;
        transaction.execute("DELETE FROM meta WHERE name IN ('failures', 'until', 'reported', 'reported_at')", [])?;
        put(&transaction, "user", Some(user))?;
        put(&transaction, "device", Some(device))?;
        Ok(transaction.commit()?)
    }

    pub fn settings(&self) -> Result<BackupSettings> {
        let stored: Option<String> = value(&lock(&self.0), "settings")?;
        // Settings a later version wrote in another way are as good as none.
        Ok(stored.and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default())
    }

    pub fn set_settings(&self, settings: BackupSettings) -> Result<()> {
        let json = serde_json::to_string(&settings).map_err(std::io::Error::other)?;
        Ok(put(&lock(&self.0), "settings", Some(json))?)
    }

    /// Up to where the photo library of the phone was looked at, as it says itself.
    pub fn seen(&self) -> Result<Option<Vec<u8>>> {
        Ok(value(&lock(&self.0), "seen")?)
    }

    /// Takes in all `assets` there are, which it was told at `now`.
    pub fn replace(&self, assets: &[PhoneAsset], seen: &[u8], now: i64) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        transaction.execute("UPDATE assets SET is_present = 0", [])?;
        take(&transaction, assets, now)?;
        put(&transaction, "seen", Some(seen))?;
        Ok(transaction.commit()?)
    }

    /// Takes in the `assets` that are new or changed and the ids of those that are `gone`.
    pub fn update(&self, assets: &[PhoneAsset], gone: &[String], seen: &[u8], now: i64) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        take(&transaction, assets, now)?;
        {
            let mut statement = transaction.prepare("UPDATE assets SET is_present = 0 WHERE local_id = ?")?;
            for id in gone {
                statement.execute([id])?;
            }
        }
        put(&transaction, "seen", Some(seen))?;
        Ok(transaction.commit()?)
    }

    /// The next assets to look at, at most `limit`: the latest arrivals first, which puts a new photo before all that
    /// was there when the backup was turned on.
    pub fn next(&self, settings: BackupSettings, wish: Wish, limit: u32, now: i64) -> Result<Vec<WaitingAsset>> {
        let connection = lock(&self.0);
        let mut statement = connection.prepare_cached(&format!(
            "SELECT a.local_id, a.is_video, a.is_in_cloud, a.is_backlog FROM assets a
             WHERE {TAKEN} AND {PENDING} AND a.not_before <= :now AND (NOT a.is_in_cloud OR :cloud)
                 AND (NOT a.is_backlog OR :backlog)
                 AND ((a.is_video AND :videos) OR (NOT a.is_video AND :photos))
                 AND NOT EXISTS (SELECT 1 FROM files f WHERE f.asset = a.key AND f.is_sending)
             ORDER BY a.arrived DESC, a.created DESC, a.key DESC LIMIT :limit",
        ))?;
        let rows = statement.query_map(
            rusqlite::named_params! {
                ":screenshots": settings.screenshots, ":now": now, ":cloud": wish.in_cloud, ":backlog": wish.backlog, ":videos": wish.videos,
                ":photos": wish.photos, ":limit": limit,
            },
            |row| {
                Ok(WaitingAsset {
                    local_id: row.get(0)?,
                    is_video: row.get(1)?,
                    is_in_cloud: row.get(2)?,
                    is_backlog: row.get(3)?,
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// When the first asset that rests after a failure may be tried again.
    pub fn next_due(&self, settings: BackupSettings, now: i64) -> Result<Option<i64>> {
        Ok(lock(&self.0).query_row(
            &format!("SELECT min(a.not_before) FROM assets a WHERE {TAKEN} AND {PENDING} AND a.not_before > :now"),
            rusqlite::named_params! { ":screenshots": settings.screenshots, ":now": now },
            |row| row.get(0),
        )?)
    }

    /// Notes the files an asset has and returns the roles of those to read. An original never changes, so it is read
    /// once; what was made of it is read again after each change.
    pub fn list(&self, local_id: &str, files: &[PhoneFile]) -> Result<Vec<ResourceRole>> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        let Some((asset, modified)) = transaction
            .query_row("SELECT key, modified FROM assets WHERE local_id = ?", [local_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })
            .optional()?
        else {
            return Ok(Vec::new());
        };
        transaction.execute("UPDATE assets SET listed = modified WHERE key = ?", [asset])?;
        let known: Vec<Role> = transaction
            .prepare("SELECT role FROM files WHERE asset = ?")?
            .query_map([asset], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for role in known.iter().filter(|role| !files.iter().any(|file| file.role == role.0)) {
            transaction.execute("DELETE FROM files WHERE asset = ? AND role = ?", params![asset, role])?;
        }
        let mut unread = Vec::new();
        for file in files {
            let is_settled = transaction.query_row(
                "INSERT INTO files (asset, role, name) VALUES (?1, ?2, ?3)
                 ON CONFLICT (asset, role) DO UPDATE SET name = excluded.name
                 RETURNING sha256 IS NOT NULL AND (uploaded IS sha256 OR failure IS NOT NULL)
                     AND (?4 OR read_at IS ?5)",
                params![asset, Role(file.role), file.name, is_original(file.role), modified],
                |row| row.get::<_, bool>(0),
            )?;
            if !is_settled {
                unread.push(file.role);
            }
        }
        if unread.is_empty() {
            settle(&transaction, asset)?;
        }
        transaction.commit()?;
        Ok(unread)
    }

    /// Keeps what was read of a file since its asset was listed. `None` when nobody listed it.
    pub fn read(&self, file: &ReadFile) -> Result<Option<FileRow>> {
        let connection = lock(&self.0);
        let key: Option<i64> = connection
            .query_row(
                "UPDATE files SET upload_id = CASE WHEN sha256 IS ?1 THEN upload_id END,
                     part_from = CASE WHEN sha256 IS ?1 THEN part_from END,
                     failure = CASE WHEN sha256 IS ?1 THEN failure END,
                     is_wanted = is_wanted AND sha256 IS ?1,
                     sha256 = ?1, bytes = ?2, read_at = (SELECT listed FROM assets WHERE key = asset)
                 WHERE role = ?3 AND asset = (SELECT key FROM assets WHERE local_id = ?4) RETURNING key",
                params![file.sha256, i64::try_from(file.bytes).unwrap_or(i64::MAX), Role(file.role), file.local_id],
                |row| row.get(0),
            )
            .optional()?;
        key.map_or(Ok(None), |key| file_row(&connection, key))
    }

    /// The originals of these assets, as they were listed, that nobody has read yet.
    pub fn unread(&self, local_ids: &[String]) -> Result<Vec<UnreadFile>> {
        let connection = lock(&self.0);
        let mut statement = connection.prepare_cached(
            "SELECT f.key, f.role FROM files f JOIN assets a ON a.key = f.asset
             WHERE a.local_id = ? AND f.sha256 IS NULL AND f.failure IS NULL",
        )?;
        let mut unread = Vec::new();
        for local_id in local_ids {
            let rows = statement.query_map([local_id], |row| {
                Ok(UnreadFile { key: row.get(0)?, local_id: local_id.clone(), role: row.get::<_, Role>(1)?.0 })
            })?;
            for file in rows {
                let file = file?;
                if is_original(file.role) {
                    unread.push(file);
                }
            }
        }
        Ok(unread)
    }

    /// The server has a file nobody read here, and these are its bytes.
    pub fn recognised(&self, key: i64, sha256: &str, now: i64) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        transaction.execute(
            "UPDATE files SET sha256 = ?1, uploaded = ?1, is_asked = 1,
                 read_at = (SELECT listed FROM assets WHERE key = asset) WHERE key = ?2",
            params![sha256, key],
        )?;
        settle_of(&transaction, key)?;
        put(&transaction, "succeeded", Some(now))?;
        Ok(transaction.commit()?)
    }

    /// Files that were read before this phone signed in anew and are still as they were, at most `limit`: the server may
    /// have them, which it says without their being read again.
    pub fn unasked(&self, limit: usize) -> Result<Vec<FileRow>> {
        let connection = lock(&self.0);
        let mut statement = connection.prepare(&format!(
            "{FILE} WHERE f.sha256 IS NOT NULL AND NOT f.is_asked AND f.uploaded IS NOT f.sha256 AND f.failure IS NULL
                 AND a.is_present ORDER BY f.key DESC LIMIT ?"
        ))?;
        let rows = statement.query_map([i64::try_from(limit).unwrap_or(i64::MAX)], file_of)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The server was asked for these files.
    pub fn set_asked(&self, keys: impl Iterator<Item = i64>) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        for key in keys {
            transaction.execute("UPDATE files SET is_asked = 1 WHERE key = ?", [key])?;
        }
        Ok(transaction.commit()?)
    }

    pub fn file(&self, key: i64) -> Result<Option<FileRow>> {
        file_row(&lock(&self.0), key)
    }

    /// The server began this upload for the bytes of the file.
    pub fn set_upload(&self, key: i64, upload: Uuid) -> Result<()> {
        lock(&self.0).execute(
            "UPDATE files SET upload_id = ?, part_from = NULL WHERE key = ?",
            params![upload.to_string(), key],
        )?;
        Ok(())
    }

    /// The next request for the file begins at this byte.
    pub fn set_part_from(&self, key: i64, offset: u64) -> Result<()> {
        lock(&self.0).execute(
            "UPDATE files SET part_from = ? WHERE key = ?",
            params![i64::try_from(offset).unwrap_or(i64::MAX), key],
        )?;
        Ok(())
    }

    /// The file was handed to iOS, or came back from it.
    pub fn set_sending(&self, key: i64, is_sending: bool) -> Result<()> {
        lock(&self.0).execute("UPDATE files SET is_sending = ? WHERE key = ?", params![is_sending, key])?;
        Ok(())
    }

    /// Takes back every file from iOS but those with these `keys`.
    pub fn keep_sending(&self, keys: &[i64]) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        transaction.execute("UPDATE files SET is_sending = 0", [])?;
        for key in keys {
            transaction.execute("UPDATE files SET is_sending = 1 WHERE key = ?", [key])?;
        }
        Ok(transaction.commit()?)
    }

    /// The server has the bytes of `file`. If other ones were read since, those are still to go up.
    pub fn uploaded(&self, file: &FileRow, now: i64) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        transaction.execute(
            "UPDATE files SET uploaded = ?, upload_id = NULL, part_from = NULL, is_sending = 0, is_wanted = 0, failure = NULL
             WHERE key = ?",
            params![file.sha256, file.key],
        )?;
        settle_of(&transaction, file.key)?;
        put(&transaction, "succeeded", Some(now))?;
        put(&transaction, "failures", None::<i64>)?;
        put(&transaction, "until", None::<i64>)?;
        Ok(transaction.commit()?)
    }

    /// The server refused the file for good. It is not sent again unless it changes or the user asks for it.
    pub fn failed(&self, key: i64, reason: &str) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        transaction.execute(
            "UPDATE files SET failure = ?, upload_id = NULL, part_from = NULL, is_sending = 0 WHERE key = ?",
            params![reason, key],
        )?;
        settle_of(&transaction, key)?;
        Ok(transaction.commit()?)
    }

    /// Lets the asset rest until the time that follows from how often it was tried; others go first.
    pub fn defer(&self, local_id: &str, until: impl FnOnce(u32) -> i64) -> Result<()> {
        let connection = lock(&self.0);
        let attempts: Option<u32> = connection
            .query_row("SELECT attempts FROM assets WHERE local_id = ?", [local_id], |row| row.get(0))
            .optional()?;
        if let Some(attempts) = attempts {
            connection.execute(
                "UPDATE assets SET attempts = attempts + 1, not_before = ? WHERE local_id = ?",
                params![until(attempts), local_id],
            )?;
        }
        Ok(())
    }

    /// The original is only in iCloud, or on the phone after all.
    pub fn set_in_cloud(&self, local_id: &str, is_in_cloud: bool) -> Result<()> {
        lock(&self.0)
            .execute("UPDATE assets SET is_in_cloud = ? WHERE local_id = ?", params![is_in_cloud, local_id])?;
        Ok(())
    }

    pub fn gone(&self, local_id: &str) -> Result<()> {
        lock(&self.0).execute("UPDATE assets SET is_present = 0 WHERE local_id = ?", [local_id])?;
        Ok(())
    }

    /// Lifts every rest, but not what was refused.
    pub fn wake(&self) -> Result<()> {
        let connection = lock(&self.0);
        connection.execute("UPDATE assets SET not_before = 0 WHERE not_before > 0", [])?;
        Ok(put(&connection, "until", None::<i64>)?)
    }

    /// Lifts the refusal of the files of an asset, or of all.
    pub fn retry(&self, local_id: Option<&str>) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        let of = "(?1 IS NULL OR local_id = ?1) AND EXISTS (SELECT 1 FROM files WHERE asset = assets.key AND failure IS NOT NULL)";
        transaction.execute(&format!("UPDATE assets SET {RETRY} WHERE {of}"), [local_id])?;
        transaction.execute(
            "UPDATE files SET is_wanted = failure = ?2, failure = NULL
             WHERE failure IS NOT NULL AND (?1 IS NULL OR asset = (SELECT key FROM assets WHERE local_id = ?1))",
            params![local_id, DELETED],
        )?;
        Ok(transaction.commit()?)
    }

    /// The server forgot at `forgotten` what the user deleted for good, so what was left out for that is due again.
    pub fn redo_deleted(&self, forgotten: Option<i64>) -> Result<()> {
        let mut connection = lock(&self.0);
        if value(&connection, "forgotten")? == forgotten {
            return Ok(());
        }
        let transaction = connection.transaction()?;
        transaction.execute(
            &format!("UPDATE assets SET {RETRY} WHERE key IN (SELECT asset FROM files WHERE failure = ?)"),
            [DELETED],
        )?;
        transaction.execute("UPDATE files SET failure = NULL WHERE failure = ?", [DELETED])?;
        put(&transaction, "forgotten", forgotten)?;
        Ok(transaction.commit()?)
    }

    pub fn counts(&self, settings: BackupSettings) -> Result<Counts> {
        let connection = lock(&self.0);
        let screenshots = rusqlite::named_params! { ":screenshots": settings.screenshots };
        let mut counts = connection.query_row(
            &format!(
                "SELECT count(*) FILTER (WHERE {PENDING} AND NOT a.is_video),
                     count(*) FILTER (WHERE {PENDING} AND a.is_video),
                     count(*) FILTER (WHERE {PENDING} AND a.is_in_cloud),
                     count(*) FILTER (WHERE NOT ({PENDING}) AND NOT a.is_video),
                     count(*) FILTER (WHERE NOT ({PENDING}) AND a.is_video)
                 FROM assets a WHERE {TAKEN} AND ({PENDING} OR NOT EXISTS
                     (SELECT 1 FROM files f WHERE f.asset = a.key AND f.failure IS NOT NULL))"
            ),
            screenshots,
            |row| {
                Ok(Counts {
                    photos_left: row.get(0)?,
                    videos_left: row.get(1)?,
                    in_cloud: row.get(2)?,
                    photos_backed_up: row.get(3)?,
                    videos_backed_up: row.get(4)?,
                    ..Counts::default()
                })
            },
        )?;
        (counts.failed, counts.deleted) = connection.query_row(
            &format!(
                "SELECT count(*), count(*) FILTER (WHERE f.failure = '{DELETED}')
                 FROM files f JOIN assets a ON a.key = f.asset WHERE f.failure IS NOT NULL AND {TAKEN}"
            ),
            screenshots,
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(counts)
    }

    pub fn failures(&self, settings: BackupSettings) -> Result<Vec<FailedFile>> {
        let connection = lock(&self.0);
        let mut statement = connection.prepare(&format!(
            "SELECT a.local_id, f.name, f.failure, f.role FROM files f JOIN assets a ON a.key = f.asset
             WHERE f.failure IS NOT NULL AND {TAKEN} ORDER BY a.arrived DESC, a.created DESC, f.key"
        ))?;
        let rows = statement.query_map(rusqlite::named_params! { ":screenshots": settings.screenshots }, |row| {
            Ok(FailedFile {
                local_id: row.get(0)?,
                name: row.get(1)?,
                reason: row.get(2)?,
                role: row.get::<_, Role>(3)?.0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// When the server last had everything or took a file.
    pub fn succeeded(&self) -> Result<Option<i64>> {
        Ok(value(&lock(&self.0), "succeeded")?)
    }

    pub fn set_succeeded(&self, now: i64) -> Result<()> {
        Ok(put(&lock(&self.0), "succeeded", Some(now))?)
    }

    pub fn pause(&self) -> Result<Pause> {
        let connection = lock(&self.0);
        Ok(Pause {
            failures: value(&connection, "failures")?.unwrap_or_default(),
            until: value(&connection, "until")?.unwrap_or_default(),
        })
    }

    pub fn set_pause(&self, pause: Pause) -> Result<()> {
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        put(&transaction, "failures", Some(pause.failures))?;
        put(&transaction, "until", Some(pause.until))?;
        Ok(transaction.commit()?)
    }

    /// The most bytes a request may carry, where something before the server lets no more pass.
    pub fn part(&self) -> Result<Option<u64>> {
        Ok(value::<i64>(&lock(&self.0), "part")?.and_then(|part| u64::try_from(part).ok()))
    }

    pub fn set_part(&self, bytes: u64) -> Result<()> {
        Ok(put(&lock(&self.0), "part", i64::try_from(bytes).ok())?)
    }

    /// What the server was told last, and when.
    pub fn reported(&self) -> Result<Option<(BackupReport, i64)>> {
        let connection = lock(&self.0);
        let report = value::<String>(&connection, "reported")?.and_then(|json| serde_json::from_str(&json).ok());
        Ok(report.zip(value(&connection, "reported_at")?))
    }

    pub fn set_reported(&self, report: &BackupReport, now: i64) -> Result<()> {
        let json = serde_json::to_string(report).map_err(std::io::Error::other)?;
        let mut connection = lock(&self.0);
        let transaction = connection.transaction()?;
        put(&transaction, "reported", Some(json))?;
        put(&transaction, "reported_at", Some(now))?;
        Ok(transaction.commit()?)
    }
}

/// Which assets may go now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct Wish {
    pub photos: bool,
    pub videos: bool,
    /// Also those whose originals have to come from iCloud first.
    pub in_cloud: bool,
    /// Also those that came with many others, as all that were there when the backup was turned on.
    pub backlog: bool,
}

fn take(transaction: &Transaction<'_>, assets: &[PhoneAsset], now: i64) -> rusqlite::Result<()> {
    let last: i64 = transaction.query_row("SELECT coalesce(max(key), 0) FROM assets", [], |row| row.get(0))?;
    let mut statement = transaction.prepare(
        "INSERT INTO assets (local_id, is_video, is_screenshot, created, modified, arrived)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (local_id) DO UPDATE SET is_video = excluded.is_video, is_screenshot = excluded.is_screenshot,
             created = excluded.created, is_present = 1, modified = excluded.modified,
             arrived = CASE WHEN modified = excluded.modified THEN arrived ELSE excluded.arrived END,
             attempts = CASE WHEN modified = excluded.modified THEN attempts ELSE 0 END,
             not_before = CASE WHEN modified = excluded.modified THEN not_before ELSE 0 END",
    )?;
    for asset in assets {
        statement.execute(params![
            asset.local_id,
            asset.is_video,
            asset.is_screenshot,
            asset.created,
            asset.modified,
            now
        ])?;
    }
    transaction.execute(
        "UPDATE assets SET is_backlog = 1
         WHERE key > ?1 AND (SELECT count(*) FROM assets WHERE key > ?1) > ?2",
        [last, BACKLOG],
    )?;
    Ok(())
}

/// Closes the asset once each of its files, as it was listed last, is on the server or refused.
fn settle(transaction: &Transaction<'_>, asset: i64) -> rusqlite::Result<()> {
    let mut statement = transaction.prepare_cached(
        "SELECT f.role, f.sha256 IS NOT NULL AND (f.uploaded IS f.sha256 OR f.failure IS NOT NULL),
             f.read_at IS a.listed
         FROM files f JOIN assets a ON a.key = f.asset WHERE f.asset = ?",
    )?;
    let is_done = statement
        .query_map([asset], |row| Ok(row.get(1)? && (is_original(row.get::<_, Role>(0)?.0) || row.get::<_, bool>(2)?)))?
        .collect::<rusqlite::Result<Vec<bool>>>()?;
    if is_done.into_iter().all(|is_done| is_done) {
        transaction.execute(
            "UPDATE assets SET settled = listed, attempts = 0, not_before = 0, is_in_cloud = 0 WHERE key = ?",
            [asset],
        )?;
    }
    Ok(())
}

fn settle_of(transaction: &Transaction<'_>, file: i64) -> rusqlite::Result<()> {
    let asset: Option<i64> =
        transaction.query_row("SELECT asset FROM files WHERE key = ?", [file], |row| row.get(0)).optional()?;
    asset.map_or(Ok(()), |asset| settle(transaction, asset))
}

fn clear(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("DELETE FROM files; DELETE FROM assets; DELETE FROM meta;")
}

const FILE: &str =
    "SELECT f.key, a.local_id, f.role, f.name, a.created, a.is_screenshot, f.sha256, f.bytes, f.upload_id,
     f.part_from, f.is_wanted FROM files f JOIN assets a ON a.key = f.asset";

fn file_row(connection: &Connection, key: i64) -> Result<Option<FileRow>> {
    let sql = format!("{FILE} WHERE f.key = ? AND f.sha256 IS NOT NULL");
    Ok(connection.query_row(&sql, [key], file_of).optional()?)
}

/// A row of [`FILE`].
fn file_of(row: &Row<'_>) -> rusqlite::Result<FileRow> {
    let count = |bytes: i64| u64::try_from(bytes).unwrap_or_default();
    Ok(FileRow {
        key: row.get(0)?,
        local_id: row.get(1)?,
        role: row.get::<_, Role>(2)?.0,
        name: row.get(3)?,
        created: row.get(4)?,
        is_screenshot: row.get(5)?,
        sha256: row.get(6)?,
        bytes: count(row.get(7)?),
        upload_id: row.get::<_, Option<String>>(8)?.and_then(|id| Uuid::parse_str(&id).ok()),
        part_from: row.get::<_, Option<i64>>(9)?.map(count),
        is_wanted: row.get(10)?,
    })
}

fn value<T: FromSql>(connection: &Connection, name: &str) -> rusqlite::Result<Option<T>> {
    connection.query_row("SELECT value FROM meta WHERE name = ?", [name], |row| row.get(0)).optional()
}

fn put(connection: &Connection, name: &str, value: Option<impl ToSql>) -> rusqlite::Result<()> {
    match value {
        Some(value) => {
            connection.execute("INSERT OR REPLACE INTO meta (name, value) VALUES (?, ?)", params![name, value])?
        }
        None => connection.execute("DELETE FROM meta WHERE name = ?", [name])?,
    };
    Ok(())
}

/// What came with the photo or video, not what somebody made of it.
fn is_original(role: ResourceRole) -> bool {
    matches!(role, ResourceRole::Photo | ResourceRole::Video | ResourceRole::AlternatePhoto | ResourceRole::PairedVideo)
}

/// A [`ResourceRole`] as the server names it.
struct Role(ResourceRole);

impl ToSql for Role {
    fn to_sql(&self, assign: Assign<'_>) -> rusqlite::Result<()> {
        super::role_name(self.0).to_sql(assign)
    }
}

impl FromSql for Role {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let name = serde_json::Value::from(value.as_str()?);
        serde_json::from_value(name).map(Self).map_err(|error| rusqlite::types::FromSqlError::Other(Box::new(error)))
    }
}
