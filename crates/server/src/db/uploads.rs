use elea_protocol::{LibraryKind, ResourceRole, UploadOutcome, Uploaded};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::resources::{role, role_name};
use super::{unknown, unsigned, uuid};

/// A resumable upload as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub id: Uuid,
    pub user: Uuid,
    pub device: Option<Uuid>,
    pub role: ResourceRole,
    pub original_filename: Option<String>,
    pub client_created_at: Option<i64>,
    pub local_id: Option<String>,
    pub cloud_id: Option<String>,
    pub camera_photo: Option<bool>,
    pub library: Option<LibraryKind>,
    /// How many bytes arrived, from the start.
    pub received: u64,
    /// The whole file's size, once the client said it.
    pub length: Option<u64>,
    /// The answer of a finished upload.
    pub finished: Option<Uploaded>,
    pub expires_at: i64,
}

pub fn create(conn: &Connection, upload: &Upload, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO uploads (id, user_id, device_id, role, original_filename, client_created_at, local_id, cloud_id, \
         camera_photo, library, received, length, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        rusqlite::params![
            upload.id.to_string(),
            upload.user.to_string(),
            upload.device.map(|device| device.to_string()),
            role_name(upload.role),
            upload.original_filename,
            upload.client_created_at,
            upload.local_id,
            upload.cloud_id,
            upload.camera_photo,
            upload.library.map(library_name),
            sql_size(upload.received)?,
            upload.length.map(sql_size).transpose()?,
            now,
            upload.expires_at,
        ],
    )?;
    Ok(())
}

pub fn find(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<Upload>> {
    conn.query_row(
        "SELECT id, user_id, device_id, role, original_filename, client_created_at, local_id, cloud_id, camera_photo, \
         received, length, asset_id, outcome, expires_at, library FROM uploads WHERE id = ?1",
        [id.to_string()],
        upload,
    )
    .optional()
}

/// Records the bytes received so far and the length, when known, and moves the expiry.
pub fn record(
    conn: &Connection,
    id: Uuid,
    received: u64,
    length: Option<u64>,
    expires_at: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE uploads SET received = ?2, length = ?3, expires_at = ?4 WHERE id = ?1",
        (id.to_string(), sql_size(received)?, length.map(sql_size).transpose()?, expires_at),
    )?;
    Ok(())
}

/// Keeps the answer of a finished upload until `expires_at`.
pub fn finish(conn: &Connection, id: Uuid, answer: Uploaded, expires_at: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE uploads SET length = received, asset_id = ?2, outcome = ?3, expires_at = ?4 WHERE id = ?1",
        (id.to_string(), answer.asset_id.to_string(), outcome_name(answer.outcome), expires_at),
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, id: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM uploads WHERE id = ?1", [id.to_string()])?;
    Ok(())
}

fn sql_size(size: u64) -> rusqlite::Result<i64> {
    i64::try_from(size).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn upload(row: &Row<'_>) -> rusqlite::Result<Upload> {
    let device: Option<String> = row.get(2)?;
    let asset: Option<String> = row.get(11)?;
    let outcome: Option<String> = row.get(12)?;
    let finished = match (asset, outcome) {
        (Some(_), Some(outcome)) => Some(Uploaded {
            asset_id: uuid(row, 11)?,
            outcome: match outcome.as_str() {
                "created" => UploadOutcome::Created,
                "extended" => UploadOutcome::Extended,
                "already_present" => UploadOutcome::AlreadyPresent,
                _ => return Err(unknown(12, &outcome)),
            },
        }),
        _ => None,
    };
    Ok(Upload {
        id: uuid(row, 0)?,
        user: uuid(row, 1)?,
        device: device.is_some().then(|| uuid(row, 2)).transpose()?,
        role: role(row, 3)?,
        original_filename: row.get(4)?,
        client_created_at: row.get(5)?,
        local_id: row.get(6)?,
        cloud_id: row.get(7)?,
        camera_photo: row.get(8)?,
        received: unsigned(9, row.get(9)?)?,
        length: row.get::<_, Option<i64>>(10)?.map(|length| unsigned(10, length)).transpose()?,
        finished,
        expires_at: row.get(13)?,
        library: row.get::<_, Option<String>>(14)?.map(|name| library(&name)).transpose()?,
    })
}

fn library_name(library: LibraryKind) -> &'static str {
    match library {
        LibraryKind::Personal => "personal",
        LibraryKind::Shared => "shared",
    }
}

fn library(name: &str) -> rusqlite::Result<LibraryKind> {
    match name {
        "personal" => Ok(LibraryKind::Personal),
        "shared" => Ok(LibraryKind::Shared),
        _ => Err(unknown(14, name)),
    }
}

fn outcome_name(outcome: UploadOutcome) -> &'static str {
    match outcome {
        UploadOutcome::Created => "created",
        UploadOutcome::Extended => "extended",
        UploadOutcome::AlreadyPresent => "already_present",
    }
}
