//! What imports did to the user's library, kept beyond them: the albums their folders became and the fields they
//! filled. The next import goes on from there and does not bring back what the user changed since.

use elea_protocol::{Coordinates, ImportSharedAlbum};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::{camera_and_location, location_of, optional_uuid};
use super::timeline::json;
use super::uuid;

/// A field of an asset that imports fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Favourite,
    Archived,
    Caption,
    Capture,
    Location,
}

impl Field {
    const ALL: [Self; 5] = [Self::Favourite, Self::Archived, Self::Caption, Self::Capture, Self::Location];

    fn name(self) -> &'static str {
        match self {
            Self::Favourite => "favourite",
            Self::Archived => "archived",
            Self::Caption => "caption",
            Self::Capture => "capture",
            Self::Location => "location",
        }
    }
}

/// The fields of the asset that an import filled before.
pub fn filled(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<Field>> {
    let mut statement = conn.prepare("SELECT field FROM imported_fields WHERE asset_id = ?1")?;
    let names = statement.query_map([asset.to_string()], |row| row.get::<_, String>(0))?;
    let names = names.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Field::ALL.into_iter().filter(|field| names.iter().any(|name| name == field.name())).collect())
}

/// Remembers that an import filled the field.
pub fn fill(conn: &Connection, asset: Uuid, field: Field) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO imported_fields (asset_id, field) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        (asset.to_string(), field.name()),
    )?;
    Ok(())
}

/// What an asset has of what an import may fill.
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    pub favourite: bool,
    pub caption: Option<String>,
    /// When the file says it was taken, or the user, in local seconds as if in UTC. The date of the file is no answer.
    pub captured: Option<i64>,
    pub position: Option<Coordinates>,
    pub fixed: Fixed,
}

/// What the user or an earlier import decided about, be it that there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixed {
    pub caption: bool,
    pub captured: bool,
    pub position: bool,
}

pub fn values(conn: &Connection, asset: Uuid) -> rusqlite::Result<Values> {
    conn.query_row(
        "SELECT a.latitude, a.longitude, a.altitude, a.location_fixed, a.favourite, a.caption, a.captured_local, \
           a.capture_fixed, a.capture_source IS 'client', p.metadata, \
           EXISTS (SELECT 1 FROM caption_origins o WHERE o.asset_id = a.id AND o.chosen = 1) \
         FROM assets a LEFT JOIN resources p ON p.id = a.primary_resource_id WHERE a.id = ?1",
        [asset.to_string()],
        |row| {
            let (_, in_file) = camera_and_location(row.get(9)?);
            let is_told_by_client: bool = row.get(8)?;
            Ok(Values {
                favourite: row.get(4)?,
                caption: row.get(5)?,
                captured: row.get::<_, Option<i64>>(6)?.filter(|_| !is_told_by_client),
                position: location_of(row, 0, in_file)?,
                fixed: Fixed { caption: row.get(10)?, captured: row.get(7)?, position: row.get(3)? },
            })
        },
    )
}

/// The album a folder of an import becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderAlbum {
    pub title: String,
    /// The album, once the first photo went into it.
    pub album: Option<Uuid>,
}

pub fn album_of(conn: &Connection, import: Uuid, directory: &str) -> rusqlite::Result<Option<FolderAlbum>> {
    conn.query_row(
        "SELECT title, album_id FROM import_albums WHERE import_id = ?1 AND directory = ?2",
        (import.to_string(), directory),
        |row| Ok(FolderAlbum { title: row.get(0)?, album: optional_uuid(row, 1)? }),
    )
    .optional()
}

/// Records the album of a folder, and whether this import made it.
pub fn set_album(conn: &Connection, import: Uuid, directory: &str, album: Uuid, created: bool) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_albums SET album_id = ?3, created = ?4 WHERE import_id = ?1 AND directory = ?2",
        (import.to_string(), directory, album.to_string(), created),
    )?;
    Ok(())
}

/// The album an earlier import made of the same folder with the same title, unless the user deleted it.
pub fn album(conn: &Connection, user: Uuid, directory: &str, title: &str) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row(
        "SELECT album_id FROM imported_albums WHERE user_id = ?1 AND directory = ?2 AND title = ?3",
        (user.to_string(), directory, title),
        |row| uuid(row, 0),
    )
    .optional()
}

/// The albums of earlier imports that folders of `import` go into and others see at `now`, by name.
pub fn shared_albums(conn: &Connection, import: Uuid, now: i64) -> rusqlite::Result<Vec<ImportSharedAlbum>> {
    let mut statement = conn.prepare(
        "SELECT DISTINCT al.id, al.name, (SELECT count(*) FROM album_members p WHERE p.album_id = al.id) AS members, \
           (SELECT count(*) FROM album_links k WHERE k.album_id = al.id \
             AND (k.expires_at IS NULL OR k.expires_at > ?2)) AS links \
         FROM import_albums i JOIN imports m ON m.id = i.import_id \
         JOIN imported_albums b ON b.user_id = m.user_id AND b.directory = i.directory AND b.title = i.title \
         JOIN albums al ON al.id = b.album_id \
         WHERE i.import_id = ?1 AND (members > 0 OR links > 0) ORDER BY al.name, al.id",
    )?;
    statement
        .query_map((import.to_string(), now), |row| {
            Ok(ImportSharedAlbum {
                id: uuid(row, 0)?,
                name: row.get(1)?,
                member_count: row.get(2)?,
                link_count: row.get(3)?,
            })
        })?
        .collect()
}

pub fn record_album(conn: &Connection, user: Uuid, directory: &str, title: &str, album: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO imported_albums (user_id, directory, title, album_id) VALUES (?1, ?2, ?3, ?4)",
        (user.to_string(), directory, title, album.to_string()),
    )?;
    Ok(())
}

/// Whether an album one of the archives `parts` made of the folder is gone, which only the user can have done.
pub fn is_album_deleted(conn: &Connection, parts: &[Uuid], directory: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM json_each(?1) j JOIN import_files f ON f.id = j.value \
           JOIN import_albums i ON i.import_id = f.import_id AND i.directory = ?2 \
           WHERE i.album_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM albums a WHERE a.id = i.album_id))",
        (json(parts)?, directory),
        |row| row.get(0),
    )
}

/// The albums the import made that hold nothing but what it put in them, apart from the trash.
pub fn own_albums(conn: &Connection, import: Uuid) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(
        "SELECT i.album_id FROM import_albums i JOIN albums l ON l.id = i.album_id \
         WHERE i.import_id = ?1 AND i.created = 1 AND NOT EXISTS (\
           SELECT 1 FROM album_assets c JOIN assets a ON a.id = c.asset_id AND a.trashed_at IS NULL \
           WHERE c.album_id = i.album_id AND NOT EXISTS (\
             SELECT 1 FROM import_entries e WHERE e.asset_id = c.asset_id AND e.import_id = ?1))",
    )?;
    statement.query_map([import.to_string()], |row| uuid(row, 0))?.collect()
}

/// Whether the asset is to go into the album: only the first time, as the user may have taken it out since.
pub fn take_into_album(conn: &Connection, album: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    let taken = conn.execute(
        "INSERT INTO imported_album_assets (album_id, asset_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        (album.to_string(), asset.to_string()),
    )?;
    Ok(taken > 0)
}
