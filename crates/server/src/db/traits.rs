//! What an asset is besides its columns, see the table `asset_traits`.

use elea_media::Trait;
use elea_protocol::AssetTraits;
use rusqlite::{Connection, Row};
use uuid::Uuid;

use super::assets::{LIVE_PHOTO, sha256, touch};
use super::{next_seq, uuid};
use crate::storage::Sha256;

/// Whether asset `a` has a camera RAW.
pub(super) const HAS_RAW: &str = "EXISTS (SELECT 1 FROM resources r WHERE r.asset_id = a.id AND r.camera_raw = 1 \
    AND r.role IN ('photo', 'alternate_photo'))";

/// Whether the contributor of asset `a` took it with a camera.
macro_rules! taken_by_contributor {
    () => {
        "a.camera_photo = 1 AND a.guest_name IS NULL \
         AND NOT EXISTS (SELECT 1 FROM asset_traits WHERE trait = 'taken_over' AND asset_id = a.id)"
    };
}
pub(super) use taken_by_contributor;

/// The column of asset `a` that [`traits`] reads.
macro_rules! trait_column {
    () => {
        "(SELECT group_concat(trait, ' ') FROM asset_traits WHERE asset_id = a.id)"
    };
}
pub(super) use trait_column;

/// The traits from the column `trait_column!`.
pub(super) fn traits(row: &Row<'_>, index: usize) -> rusqlite::Result<AssetTraits> {
    let names: Option<String> = row.get(index)?;
    let has = |name: &str| names.as_deref().is_some_and(|names| names.split(' ').any(|other| other == name));
    Ok(AssetTraits {
        selfie: has("selfie"),
        panorama: has("panorama"),
        screenshot: has("screenshot"),
        document: has("document"),
        receipt: has("receipt"),
        handwriting: has("handwriting"),
        illustration: has("illustration"),
        qr_code: has("qr_code"),
    })
}

fn name(kind: Trait) -> &'static str {
    match kind {
        Trait::Selfie => "selfie",
        Trait::Panorama => "panorama",
        Trait::Screenshot => "screenshot",
    }
}

/// Adds what a file of the asset says it is, and returns whether that was news.
pub(super) fn add(conn: &Connection, asset: Uuid, traits: &[Trait]) -> rusqlite::Result<bool> {
    let mut added = 0;
    for kind in traits {
        added += conn.execute(
            "INSERT INTO asset_traits (trait, asset_id) SELECT ?1, id FROM assets WHERE id = ?2 ON CONFLICT DO NOTHING",
            (name(*kind), asset.to_string()),
        )?;
    }
    if added > 0 {
        super::contents::settle(conn, &[asset])?;
    }
    Ok(added > 0)
}

/// Works out again whether the asset has a RAW and whether it moves, after its files or which of them it shows changed.
/// Returns whether either is news.
pub fn settle(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    let id = asset.to_string();
    let mut changed = 0;
    for (kind, holds) in [("raw", HAS_RAW), ("live", LIVE_PHOTO)] {
        let now = format!("SELECT ?2, a.id FROM assets a WHERE a.id = ?1 AND {holds}");
        changed += conn.execute(
            &format!("DELETE FROM asset_traits WHERE asset_id = ?1 AND trait = ?2 AND NOT EXISTS ({now})"),
            (&id, kind),
        )?;
        changed += conn.execute(
            &format!("INSERT INTO asset_traits (trait, asset_id) {now} ON CONFLICT DO NOTHING"),
            (&id, kind),
        )?;
    }
    Ok(changed > 0)
}

/// Gives the `copy` of an asset for another contributor or the same one what the asset is.
pub(super) fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    let ids = (asset.to_string(), copy.to_string());
    conn.execute(
        "INSERT INTO asset_traits (trait, asset_id) \
         SELECT trait, ?2 FROM asset_traits WHERE asset_id = ?1 \
         UNION SELECT 'taken_over', c.id FROM assets a JOIN assets c ON c.id = ?2 \
           WHERE a.id = ?1 AND a.contributor_id <> c.contributor_id",
        (&ids.0, &ids.1),
    )?;
    conn.execute(
        "INSERT INTO asset_traits_pending (asset_id) SELECT ?2 FROM asset_traits_pending WHERE asset_id = ?1",
        (&ids.0, &ids.1),
    )?;
    super::contents::copy(conn, asset, copy)?;
    super::codes::copy(conn, asset, copy)
}

/// An asset from before traits, with its photos.
#[derive(Debug, Clone)]
pub struct Pending {
    pub asset: Uuid,
    pub photos: Vec<PendingPhoto>,
}

#[derive(Debug, Clone)]
pub struct PendingPhoto {
    pub sha256: Sha256,
    /// exiftool's JSON object.
    pub metadata: String,
    pub filename: Option<String>,
}

/// The next `limit` assets to look at, the newest first; those with a file that could not be read come last.
pub fn pending(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Pending>> {
    let mut photos = conn.prepare(
        "SELECT blob_sha256, metadata, original_filename FROM resources \
         WHERE asset_id = ?1 AND kind = 'image' AND metadata IS NOT NULL",
    )?;
    let mut assets =
        conn.prepare("SELECT asset_id FROM asset_traits_pending ORDER BY attempts, asset_id DESC LIMIT ?1")?;
    assets
        .query_map([limit], |row| uuid(row, 0))?
        .map(|asset| {
            let asset = asset?;
            let photos = photos
                .query_map([asset.to_string()], |row| {
                    Ok(PendingPhoto { sha256: sha256(row, 0)?, metadata: row.get(1)?, filename: row.get(2)? })
                })?
                .collect::<Result<_, _>>()?;
            Ok(Pending { asset, photos })
        })
        .collect()
}

/// Records what the files of a pending asset say it is. Clients hear of it only where that is news to them, but what was
/// counted before no longer holds either way.
pub fn record(conn: &Connection, asset: Uuid, traits: &[Trait]) -> rusqlite::Result<()> {
    let settled = settle(conn, asset)?;
    if add(conn, asset, traits)? {
        touch(conn, asset)?;
    } else if settled {
        next_seq(conn)?;
    }
    conn.execute("DELETE FROM asset_traits_pending WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Puts an asset with a file that could not be read behind the others.
pub fn postpone(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE asset_traits_pending SET attempts = attempts + 1 WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}
