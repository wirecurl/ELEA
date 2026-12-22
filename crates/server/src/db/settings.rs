use elea_protocol::Settings;
use rusqlite::Connection;

pub fn get(conn: &Connection) -> rusqlite::Result<Settings> {
    conn.query_row("SELECT snapshots_enabled, trash_days FROM settings WHERE id = 1", [], |row| {
        Ok(Settings { snapshots_enabled: row.get(0)?, trash_days: row.get(1)? })
    })
}

pub fn set(conn: &Connection, settings: &Settings) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE settings SET snapshots_enabled = ?1, trash_days = ?2 WHERE id = 1",
        (settings.snapshots_enabled, settings.trash_days),
    )?;
    Ok(())
}
