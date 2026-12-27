use elea_protocol::{AssetKey, AssetKeyKind};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::sight::in_library_of;
use super::uuid;

/// Another name an asset is known by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub kind: KeyKind,
    /// The device id for a device's local id, the user id for a cloud id, the import source for an Immich id; each
    /// belongs to one user.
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

/// Keys only the user `?2` can use: the local ids of their devices and their cloud ids.
pub(super) const OWN: &str = "((kind = 'device_local' AND scope IN (SELECT id FROM devices WHERE user_id = ?2)) \
                              OR (kind = 'cloud' AND scope = ?2))";

/// The keys of `asset` that `user` can use.
pub fn own(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Vec<AssetKey>> {
    let mut statement = conn
        .prepare(&format!("SELECT kind, scope, key FROM asset_keys WHERE asset_id = ?1 AND {OWN} ORDER BY 1, 2, 3"))?;
    statement
        .query_map((asset.to_string(), user.to_string()), |row| {
            let kind: String = row.get(0)?;
            let (kind, device_id) = match kind.as_str() {
                "device_local" => (AssetKeyKind::DeviceLocal, Some(uuid(row, 1)?)),
                "cloud" => (AssetKeyKind::Cloud, None),
                _ => return Err(super::unknown(0, &kind)),
            };
            Ok(AssetKey { kind, device_id, key: row.get(2)? })
        })?
        .collect()
}

/// Whether a device, a cloud or an Immich source knows the asset.
pub fn has_any(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM asset_keys WHERE asset_id = ?1)", [asset.to_string()], |row| {
        row.get(0)
    })
}

/// The asset a key names, and whether it is in a library of `user`.
pub fn find(conn: &Connection, user: Uuid, key: &Key) -> rusqlite::Result<Option<(Uuid, bool)>> {
    conn.query_row(
        concat!(
            "SELECT k.asset_id, EXISTS (SELECT 1 FROM assets a ",
            in_library_of!("a.library_id", "?4"),
            " WHERE a.id = k.asset_id) FROM asset_keys k WHERE k.kind = ?1 AND k.scope = ?2 AND k.key = ?3",
        ),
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
