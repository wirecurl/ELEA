//! Where the subject of a photo and its sky are, as models found them. A map is named by the hash of its PNG and stays as
//! long as the photo, since edits and their history name it. What was found last is kept beside the maps, so nobody waits
//! for a model to look at a file it saw already.

use elea_protocol::SubjectKind;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use crate::storage::Sha256;

/// What a model said of a photo: the hash of the map, or `None` when there is nothing of the kind in it.
pub type Finding = Option<String>;

fn name_of(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Subject => "subject",
        SubjectKind::Sky => "sky",
    }
}

/// What `model` found in the file `source` of a photo, unless it is yet to look at it.
pub fn found(
    conn: &Connection,
    asset: Uuid,
    kind: SubjectKind,
    model: &str,
    source: &Sha256,
) -> rusqlite::Result<Option<Finding>> {
    conn.query_row(
        "SELECT map_sha256 FROM subject_findings \
         WHERE asset_id = ?1 AND kind = ?2 AND model = ?3 AND source_sha256 = ?4",
        (asset.to_string(), name_of(kind), model, source.to_string()),
        |row| row.get(0),
    )
    .optional()
}

/// Keeps what `model` found in the file `source` of a photo: the PNG of a map, or that there is nothing of
/// the kind.
pub fn keep(
    conn: &Connection,
    asset: Uuid,
    kind: SubjectKind,
    model: &str,
    source: &Sha256,
    map: Option<&[u8]>,
) -> rusqlite::Result<Finding> {
    let (id, kind) = (asset.to_string(), name_of(kind));
    let finding = map.map(|png| Sha256::of(png).to_string());
    if let (Some(sha256), Some(png)) = (&finding, map) {
        conn.execute(
            "INSERT INTO subject_maps (asset_id, kind, sha256, content) VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
            (&id, kind, sha256, png),
        )?;
    }
    conn.execute(
        "INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT (asset_id, kind) DO UPDATE SET model = excluded.model, source_sha256 = excluded.source_sha256, \
           map_sha256 = excluded.map_sha256",
        (&id, kind, model, source.to_string(), &finding),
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

/// Whether the photo has the map, which an edit of it may name as one of this kind then.
pub fn has(conn: &Connection, asset: Uuid, kind: SubjectKind, sha256: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM subject_maps WHERE asset_id = ?1 AND kind = ?2 AND sha256 = ?3)",
        (asset.to_string(), name_of(kind), sha256),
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

/// Gives `other` the maps of `asset`, for the edits that come along, and what was found, unless it has a finding
/// of its own.
pub(super) fn copy(conn: &Connection, asset: Uuid, other: Uuid) -> rusqlite::Result<()> {
    let ids = (asset.to_string(), other.to_string());
    conn.execute(
        "INSERT INTO subject_maps (asset_id, kind, sha256, content) \
         SELECT ?2, kind, sha256, content FROM subject_maps WHERE asset_id = ?1 ON CONFLICT DO NOTHING",
        (&ids.0, &ids.1),
    )?;
    conn.execute(
        "INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) \
         SELECT ?2, kind, model, source_sha256, map_sha256 FROM subject_findings WHERE asset_id = ?1 ON CONFLICT DO NOTHING",
        (&ids.0, &ids.1),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use SubjectKind::{Sky, Subject};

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
            assert_eq!(found(tx, asset, Subject, "m", &file)?, None, "nobody asked yet");
            let first = keep(tx, asset, Subject, "m", &file, Some(b"first"))?.expect("a map");
            assert_eq!(first, Sha256::of(b"first").to_string());
            assert_eq!(found(tx, asset, Subject, "m", &file)?, Some(Some(first.clone())));
            assert_eq!(found(tx, asset, Subject, "newer", &file)?, None);
            assert_eq!(found(tx, asset, Subject, "m", &edited)?, None);
            assert_eq!(found(tx, other, Subject, "m", &file)?, None);

            assert_eq!(keep(tx, asset, Subject, "m", &edited, None)?, None);
            assert_eq!(found(tx, asset, Subject, "m", &edited)?, Some(None), "no subject in it");
            assert_eq!(
                keep(tx, asset, Subject, "newer", &file, Some(b"first"))?,
                Some(first.clone()),
                "the same map once more"
            );
            let second = keep(tx, asset, Subject, "newer", &edited, Some(b"second"))?.expect("a map");
            for (sha256, content) in [(&first, b"first".as_slice()), (&second, b"second")] {
                assert!(has(tx, asset, Subject, sha256)?);
                assert_eq!(map(tx, asset, sha256)?.as_deref(), Some(content));
                assert!(!has(tx, other, Subject, sha256)?, "of another photo");
                assert_eq!(map(tx, other, sha256)?, None);
            }
            let maps: i64 = tx.query_row("SELECT count(*) FROM subject_maps", [], |row| row.get(0))?;
            assert_eq!(maps, 2);

            assert_eq!(found(tx, asset, Sky, "newer", &edited)?, None, "nobody asked for the sky");
            assert!(!has(tx, asset, Sky, &first)?);
            assert_eq!(keep(tx, asset, Sky, "newer", &edited, Some(b"first"))?, Some(first.clone()));
            assert!(has(tx, asset, Sky, &first)? && has(tx, asset, Subject, &first)?, "the same pixels are both");
            assert_eq!(found(tx, asset, Subject, "newer", &edited)?, Some(Some(second.clone())));
            copy(tx, asset, other)?;
            assert_eq!(found(tx, other, Sky, "newer", &edited)?, Some(Some(first.clone())));
            assert!(has(tx, other, Sky, &first)? && !has(tx, other, Sky, &second)?, "each stays what it is");
            Ok::<_, Error>(())
        });
        checked.await.expect("written");
    }
}
