use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;

/// Another name an asset is known by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub kind: KeyKind,
    /// The device id for a device's local id, the user id for a cloud id, the Immich source for an Immich id.
    pub scope: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    DeviceLocal,
    Cloud,
    Immich,
}

impl KeyKind {
    fn name(self) -> &'static str {
        match self {
            Self::DeviceLocal => "device_local",
            Self::Cloud => "cloud",
            Self::Immich => "immich",
        }
    }
}

/// The asset a key names, and whether `user` may see it.
pub fn find(conn: &Connection, user: Uuid, key: &Key) -> rusqlite::Result<Option<(Uuid, bool)>> {
    conn.query_row(
        "SELECT k.asset_id, EXISTS (SELECT 1 FROM assets a JOIN library_members m ON m.library_id = a.library_id \
           WHERE a.id = k.asset_id AND m.user_id = ?4) \
         FROM asset_keys k WHERE k.kind = ?1 AND k.scope = ?2 AND k.key = ?3",
        (key.kind.name(), &key.scope, &key.value, user.to_string()),
        |row| Ok((uuid(row, 0)?, row.get(1)?)),
    )
    .optional()
}

/// Records the key for `asset` unless it already names an asset. Returns whether it was recorded.
pub fn record(conn: &Connection, asset: Uuid, key: &Key, now: i64) -> rusqlite::Result<bool> {
    let added = conn.execute(
        "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT DO NOTHING",
        (key.kind.name(), &key.scope, &key.value, asset.to_string(), now),
    )?;
    Ok(added > 0)
}
