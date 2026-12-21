use rusqlite::Connection;

/// Whether any account exists; a server without one still needs its first admin.
pub fn any(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |row| row.get(0))
}
