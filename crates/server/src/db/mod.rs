//! Queries, grouped by the tables they work on. Functions take a connection or a transaction and leave transaction
//! boundaries to the caller. Ids are UUIDv7 stored as text, times Unix seconds.

use rusqlite::types::Type;
use rusqlite::{Connection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

pub mod album_access;
pub mod album_counts;
pub mod album_links;
pub mod album_members;
pub mod album_rules;
pub mod albums;
pub mod alerts;
pub mod assets;
pub mod blob_checks;
pub mod codes;
pub mod collections;
pub mod commands;
pub mod contents;
pub mod copies;
pub mod corrections;
mod counted;
mod counting;
pub mod deleted_files;
pub mod device_backups;
pub mod devices;
pub mod duplicates;
pub mod edits;
pub mod embeddings;
pub mod faces;
pub mod folder_import;
pub mod guests;
pub mod hidden;
pub mod immich;
pub mod import_entries;
pub mod imported;
pub mod imports;
pub mod invitations;
pub mod jobs;
pub mod keys;
pub mod labels;
pub mod libraries;
pub mod lights;
pub mod luts;
pub mod memories;
pub mod navigation;
pub mod nearby;
pub mod notices;
pub mod oidc;
pub mod passkeys;
pub mod people;
pub mod pins;
pub mod places;
pub mod presets;
pub mod raws;
pub mod reading;
pub mod removals;
pub mod resources;
pub mod rules;
pub mod schedules;
pub mod sessions;
pub mod settings;
pub mod sidecars;
pub mod sight;
pub mod stacks;
pub mod subjects;
pub mod sync;
pub mod texts;
pub mod timeline;
pub mod traits;
pub mod trash;
pub mod trims;
pub mod trips;
pub mod uploads;
pub mod users;

/// The current time as stored.
pub fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// The current time in Unix milliseconds, for what is compared with the ids clients make.
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// The next value of the server-wide sequence. Every change to a row that clients mirror stores it in `seq`.
pub fn next_seq(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("UPDATE sequence SET value = value + 1 RETURNING value", [], |row| row.get(0))
}

/// The sequence number of the latest change.
pub fn current_seq(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT value FROM sequence", [], |row| row.get(0))
}

pub(crate) fn uuid(row: &Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    let text: String = row.get(index)?;
    Uuid::parse_str(&text).map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}

/// The error for a text column holding a value the code does not know.
fn unknown(index: usize, text: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, format!("unknown value {text}").into())
}

/// A column that holds no negative integers.
pub(crate) fn unsigned(index: usize, value: i64) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Integer, error.into()))
}

fn time(row: &Row<'_>, index: usize) -> rusqlite::Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(row.get(index)?)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Integer, error.into()))
}
