use elea_protocol::Settings;
use rusqlite::Connection;
use time::OffsetDateTime;
use uuid::Uuid;

pub fn get(conn: &Connection) -> rusqlite::Result<Settings> {
    conn.query_row("SELECT snapshots_enabled, trash_days FROM settings WHERE id = 1", [], |row| {
        Ok(Settings { snapshots_enabled: row.get(0)?, trash_days: row.get(1)? })
    })
}

pub fn set(conn: &Connection, settings: &Settings, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE settings SET snapshots_enabled = ?1, trash_days = ?2, \
           snapshots_since = CASE WHEN ?1 > snapshots_enabled THEN ?3 ELSE snapshots_since END WHERE id = 1",
        (settings.snapshots_enabled, settings.trash_days, now),
    )?;
    Ok(())
}

/// Since when nightly snapshots are due, `None` while they are off.
pub fn snapshots_since(conn: &Connection) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT CASE WHEN snapshots_enabled THEN snapshots_since END FROM settings WHERE id = 1",
        [],
        |row| row.get(0),
    )
}

pub fn smart_search_enabled(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT smart_search_enabled FROM settings WHERE id = 1", [], |row| row.get(0))
}

pub fn set_smart_search_enabled(conn: &Connection, enabled: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE settings SET smart_search_enabled = ?1 WHERE id = 1", [enabled])?;
    Ok(())
}

pub fn text_recognition_enabled(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT text_recognition_enabled FROM settings WHERE id = 1", [], |row| row.get(0))
}

pub fn set_text_recognition_enabled(conn: &Connection, enabled: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE settings SET text_recognition_enabled = ?1 WHERE id = 1", [enabled])?;
    Ok(())
}

/// Whether the server finds the subjects of photos.
pub fn subjects_enabled(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT subjects_enabled FROM settings WHERE id = 1", [], |row| row.get(0))
}

pub fn set_subjects_enabled(conn: &Connection, enabled: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE settings SET subjects_enabled = ?1 WHERE id = 1", [enabled])?;
    Ok(())
}

/// Whether every user may import from the server's import folder.
pub fn import_folder_open(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT import_folder_open FROM settings WHERE id = 1", [], |row| row.get(0))
}

pub fn set_import_folder_open(conn: &Connection, open: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE settings SET import_folder_open = ?1 WHERE id = 1", [open])?;
    Ok(())
}

pub fn faces_enabled(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT faces_enabled FROM settings WHERE id = 1", [], |row| row.get(0))
}

pub fn faces_licence_accepted_at(conn: &Connection) -> rusqlite::Result<Option<OffsetDateTime>> {
    conn.query_row("SELECT faces_licence_accepted_at FROM settings WHERE id = 1", [], |row| {
        super::assets::optional_time(row, 0)
    })
}

/// Turns the search for faces on, for which `admin` accepts the licence of the models.
pub fn enable_faces(conn: &Connection, admin: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE settings SET faces_enabled = 1, faces_licence_accepted_at = ?1, faces_licence_accepted_by = ?2 \
         WHERE id = 1",
        (now, admin.to_string()),
    )?;
    Ok(())
}

pub fn disable_faces(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("UPDATE settings SET faces_enabled = 0 WHERE id = 1", [])?;
    Ok(())
}

/// Whether links may let guests add photos.
pub fn guests_may_add(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT guests_may_add FROM settings WHERE id = 1", [], |row| row.get(0))
}

/// The clients of everybody hear of it, since their links change what they do.
pub fn set_guests_may_add(conn: &Connection, enabled: bool) -> rusqlite::Result<()> {
    let changed =
        conn.execute("UPDATE settings SET guests_may_add = ?1 WHERE id = 1 AND guests_may_add <> ?1", [enabled])?;
    if changed > 0 {
        conn.execute("UPDATE users SET guest_files_seq = ?1", [super::next_seq(conn)?])?;
    }
    Ok(())
}
