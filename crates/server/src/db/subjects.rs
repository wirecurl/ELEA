//! Where the subject of a photo is, as models found it. A map is named by the hash of its PNG and stays as long as the
//! photo, since edits and their history name it. What was found last is kept beside the maps, so nobody waits for a model
//! to look at a file it saw already.

use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use crate::storage::Sha256;

/// What a model said of a photo: the hash of the map, or `None` when there is no subject in it.
pub type Finding = Option<String>;

/// What `model` found in the file `source` of a photo, unless it is yet to look at it.
pub fn found(conn: &Connection, asset: Uuid, model: &str, source: &Sha256) -> rusqlite::Result<Option<Finding>> {
    conn.query_row(
        "SELECT map_sha256 FROM subject_findings WHERE asset_id = ?1 AND model = ?2 AND source_sha256 = ?3",
        (asset.to_string(), model, source.to_string()),
        |row| row.get(0),
    )
    .optional()
}

/// Keeps what `model` found in the file `source` of a photo: the PNG of a map, or that there is no subject.
pub fn keep(
    conn: &Connection,
    asset: Uuid,
    model: &str,
    source: &Sha256,
    map: Option<&[u8]>,
) -> rusqlite::Result<Finding> {
    let id = asset.to_string();
    let finding = map.map(|png| Sha256::of(png).to_string());
    if let (Some(sha256), Some(png)) = (&finding, map) {
        conn.execute(
            "INSERT INTO subject_maps (asset_id, sha256, content) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            (&id, sha256, png),
        )?;
    }
    conn.execute(
        "INSERT INTO subject_findings (asset_id, model, source_sha256, map_sha256) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (asset_id) DO UPDATE SET model = excluded.model, source_sha256 = excluded.source_sha256, \
           map_sha256 = excluded.map_sha256",
        (&id, model, source.to_string(), &finding),
    )?;
    Ok(finding)
}

/// The PNG of a map of the photo.
pub fn map(conn: &Connection, asset: Uuid, sha256: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    conn.query_row(
        "SELECT content FROM subject_maps WHERE asset_id = ?1 AND sha256 = ?2",
        (asset.to_string(), sha256),
        |row| row.get(0),
    )
    .optional()
}

/// Whether the photo has the map, which an edit of it may name then.
pub fn has(conn: &Connection, asset: Uuid, sha256: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM subject_maps WHERE asset_id = ?1 AND sha256 = ?2)",
        (asset.to_string(), sha256),
        |row| row.get(0),
    )
}

/// How many bytes the maps of the photos in `library` take.
pub fn size_in(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        "SELECT ifnull(sum(length(m.content)), 0) FROM subject_maps m JOIN assets a ON a.id = m.asset_id \
         WHERE a.library_id = ?1",
        [library.to_string()],
        |row| super::unsigned(0, row.get(0)?),
    )
}

/// Gives `other` the maps of `asset`, for the edits that come along, and what was found, unless it has a finding.
pub(super) fn copy(conn: &Connection, asset: Uuid, other: Uuid) -> rusqlite::Result<()> {
    let ids = (asset.to_string(), other.to_string());
    conn.execute(
        "INSERT INTO subject_maps (asset_id, sha256, content) \
         SELECT ?2, sha256, content FROM subject_maps WHERE asset_id = ?1 ON CONFLICT DO NOTHING",
        (&ids.0, &ids.1),
    )?;
    conn.execute(
        "INSERT INTO subject_findings (asset_id, model, source_sha256, map_sha256) \
         SELECT ?2, model, source_sha256, map_sha256 FROM subject_findings WHERE asset_id = ?1 ON CONFLICT DO NOTHING",
        (&ids.0, &ids.1),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::testing::{TestApp, fixtures};

    #[tokio::test]
    async fn what_was_found_counts_for_its_model_and_file_and_every_map_stays() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        let other = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "b.jpg", 1)).await;

        let checked = app.store().write(move |tx| {
            let (file, edited) = (Sha256::of(b"file"), Sha256::of(b"edited elsewhere"));
            assert_eq!(found(tx, asset, "m", &file)?, None, "nobody asked yet");
            let first = keep(tx, asset, "m", &file, Some(b"first"))?.expect("a map");
            assert_eq!(first, Sha256::of(b"first").to_string());
            assert_eq!(found(tx, asset, "m", &file)?, Some(Some(first.clone())));
            assert_eq!(found(tx, asset, "newer", &file)?, None);
            assert_eq!(found(tx, asset, "m", &edited)?, None);
            assert_eq!(found(tx, other, "m", &file)?, None);

            assert_eq!(keep(tx, asset, "m", &edited, None)?, None);
            assert_eq!(found(tx, asset, "m", &edited)?, Some(None), "no subject in it");
            assert_eq!(keep(tx, asset, "newer", &file, Some(b"first"))?, Some(first.clone()), "the same map once more");
            let second = keep(tx, asset, "newer", &edited, Some(b"second"))?.expect("a map");
            for (sha256, content) in [(&first, b"first".as_slice()), (&second, b"second")] {
                assert!(has(tx, asset, sha256)?);
                assert_eq!(map(tx, asset, sha256)?.as_deref(), Some(content));
                assert!(!has(tx, other, sha256)?, "of another photo");
                assert_eq!(map(tx, other, sha256)?, None);
            }
            let maps: i64 = tx.query_row("SELECT count(*) FROM subject_maps", [], |row| row.get(0))?;
            assert_eq!(maps, 2);
            Ok::<_, Error>(())
        });
        checked.await.expect("written");
    }
}
