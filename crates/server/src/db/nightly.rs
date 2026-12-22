use jiff::civil::Date;
use rusqlite::Connection;
use rusqlite::types::Type;

/// The last night whose nightly jobs were queued.
pub fn last(conn: &Connection) -> rusqlite::Result<Option<Date>> {
    let text: Option<String> = conn.query_row("SELECT last_night FROM nightly WHERE id = 1", [], |row| row.get(0))?;
    text.map(|text| {
        text.parse()
            .map_err(|error: jiff::Error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
    })
    .transpose()
}

pub fn set_last(conn: &Connection, night: Date) -> rusqlite::Result<()> {
    conn.execute("UPDATE nightly SET last_night = ?1 WHERE id = 1", [night.to_string()])?;
    Ok(())
}
