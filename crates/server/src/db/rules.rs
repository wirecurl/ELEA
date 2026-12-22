use elea_protocol::ContributionRule;
use rusqlite::Connection;
use rusqlite::types::Type;
use time::Date;
use time::format_description::well_known::Iso8601;
use uuid::Uuid;

use super::next_seq;

/// The contribution rules of `user`, in the order they were set.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<ContributionRule>> {
    let mut statement = conn
        .prepare("SELECT start_date, camera_only FROM contribution_rules WHERE user_id = ?1 ORDER BY created_at, id")?;
    statement
        .query_map([user.to_string()], |row| {
            let start_date = row
                .get::<_, Option<String>>(0)?
                .map(|text| Date::parse(&text, &Iso8601::DATE))
                .transpose()
                .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))?;
            Ok(ContributionRule { start_date, camera_only: row.get(1)? })
        })?
        .collect()
}

/// Replaces the contribution rules of `user` and marks them changed for the user's other clients, unless they are the
/// same. Dates must lie in the years 1 to 9999, as the column stores them.
pub fn replace(conn: &Connection, user: Uuid, rules: &[ContributionRule], now: i64) -> rusqlite::Result<()> {
    if list(conn, user)? == rules {
        return Ok(());
    }
    conn.execute("DELETE FROM contribution_rules WHERE user_id = ?1", [user.to_string()])?;
    conn.execute("UPDATE users SET rules_seq = ?1 WHERE id = ?2", (next_seq(conn)?, user.to_string()))?;
    let mut insert = conn.prepare(
        "INSERT INTO contribution_rules (id, user_id, start_date, camera_only, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for rule in rules {
        let start_date = rule
            .start_date
            .map(|date| date.format(&Iso8601::DATE))
            .transpose()
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        insert.execute((Uuid::now_v7().to_string(), user.to_string(), start_date, rule.camera_only, now))?;
    }
    Ok(())
}
