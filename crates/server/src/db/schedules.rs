use jiff::civil::{Date, Time};
use rusqlite::Connection;
use rusqlite::types::Type;

/// When something runs by itself, once a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schedule {
    pub enabled: bool,
    /// `None` for the time the operator set.
    pub at: Option<Time>,
    /// The last day it was looked at for, whether it was turned on then or not.
    pub last_day: Option<Date>,
}

pub fn get(conn: &Connection, name: &str) -> rusqlite::Result<Schedule> {
    conn.query_row(
        "SELECT coalesce(enabled, (SELECT snapshots_enabled FROM settings WHERE id = 1)), at, last_day \
         FROM schedules WHERE name = ?1",
        [name],
        |row| {
            let at: Option<String> = row.get(1)?;
            Ok(Schedule {
                enabled: row.get(0)?,
                at: at.map(|at| Time::strptime("%H:%M", at)).transpose().map_err(|error| malformed(1, error))?,
                last_day: row
                    .get::<_, Option<String>>(2)?
                    .map(|day| day.parse())
                    .transpose()
                    .map_err(|error| malformed(2, error))?,
            })
        },
    )
}

fn malformed(column: usize, error: jiff::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
}

/// Turns the schedule on or off; not for snapshots, whose setting decides.
pub fn set_enabled(conn: &Connection, name: &str, enabled: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE schedules SET enabled = ?2 WHERE name = ?1", (name, enabled))?;
    Ok(())
}

/// Sets the time. The day it was last looked at for was one by the old time and is forgotten.
pub fn set_time(conn: &Connection, name: &str, at: Time) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE schedules SET at = ?2, last_day = NULL WHERE name = ?1",
        (name, at.strftime("%H:%M").to_string()),
    )?;
    Ok(())
}

pub fn set_last_day(conn: &Connection, name: &str, day: Date) -> rusqlite::Result<()> {
    conn.execute("UPDATE schedules SET last_day = ?2 WHERE name = ?1", (name, day.to_string()))?;
    Ok(())
}
