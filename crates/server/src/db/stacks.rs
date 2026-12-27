use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::{next_seq, uuid};

/// Brings the burst stack of `burst_id` in `library` in line with its visible assets: two or more form a stack, whose
/// key photo stays the one it was, else the earliest; fewer dissolve it.
pub fn restack_burst(conn: &Connection, library: Uuid, burst_id: &str, now: i64) -> rusqlite::Result<()> {
    let (library, burst) = (library.to_string(), burst_id.to_owned());
    let mut statement = conn.prepare(
        "SELECT id FROM assets WHERE library_id = ?1 AND burst_id = ?2 AND primary_resource_id IS NOT NULL \
         ORDER BY captured_local IS NULL, captured_local, captured_nanos, id",
    )?;
    let members: Vec<Uuid> = statement.query_map((&library, &burst), |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    let stack: Option<(Uuid, Uuid)> = conn
        .query_row(
            "SELECT id, key_asset_id FROM stacks WHERE library_id = ?1 AND burst_id = ?2",
            (&library, &burst),
            |row| Ok((uuid(row, 0)?, uuid(row, 1)?)),
        )
        .optional()?;
    let &[first, _, ..] = members.as_slice() else {
        return dissolve(conn, stack, now);
    };
    let id = if let Some((id, key)) = stack {
        if !members.contains(&key) {
            conn.execute(
                "UPDATE stacks SET key_asset_id = ?1, seq = ?2 WHERE id = ?3",
                (first.to_string(), next_seq(conn)?, id.to_string()),
            )?;
        }
        id
    } else {
        let id = Uuid::now_v7();
        conn.execute(
            "INSERT INTO stacks (id, library_id, kind, burst_id, key_asset_id, created_at, seq) \
             VALUES (?1, ?2, 'burst', ?3, ?4, ?5, ?6)",
            (id.to_string(), &library, &burst, first.to_string(), now, next_seq(conn)?),
        )?;
        id
    };
    let id = id.to_string();
    for member in &members {
        conn.execute(
            "UPDATE assets SET stack_id = ?1, seq = ?2 WHERE id = ?3 AND stack_id IS NOT ?1",
            (&id, next_seq(conn)?, member.to_string()),
        )?;
    }
    let mut leaving = conn.prepare("SELECT id FROM assets WHERE stack_id = ?1")?;
    let leaving: Vec<Uuid> = leaving.query_map([&id], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    for asset in leaving.into_iter().filter(|asset| !members.contains(asset)) {
        conn.execute(
            "UPDATE assets SET stack_id = NULL, seq = ?1 WHERE id = ?2",
            (next_seq(conn)?, asset.to_string()),
        )?;
    }
    super::hidden::settle(conn, first)
}

/// Makes the asset the key photo of its stack; `false` when it is in none.
pub fn set_key(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    let stack: Option<String> =
        conn.query_row("SELECT stack_id FROM assets WHERE id = ?1", [asset.to_string()], |row| row.get(0))?;
    let Some(stack) = stack else {
        return Ok(false);
    };
    conn.execute(
        "UPDATE stacks SET key_asset_id = ?1, seq = ?2 WHERE id = ?3 AND key_asset_id IS NOT ?1",
        (asset.to_string(), next_seq(conn)?, stack),
    )?;
    Ok(true)
}

fn dissolve(conn: &Connection, stack: Option<(Uuid, Uuid)>, now: i64) -> rusqlite::Result<()> {
    let Some((id, _)) = stack else {
        return Ok(());
    };
    let mut statement = conn.prepare("SELECT id FROM assets WHERE stack_id = ?1")?;
    let members: Vec<Uuid> = statement.query_map([id.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    for asset in members {
        conn.execute(
            "UPDATE assets SET stack_id = NULL, seq = ?1 WHERE id = ?2",
            (next_seq(conn)?, asset.to_string()),
        )?;
    }
    conn.execute(
        "INSERT INTO stack_deletions (stack_id, library_id, seq, created_at) \
         SELECT id, library_id, ?2, ?3 FROM stacks WHERE id = ?1",
        (id.to_string(), next_seq(conn)?, now),
    )?;
    conn.execute("DELETE FROM stacks WHERE id = ?1", [id.to_string()])?;
    Ok(())
}
