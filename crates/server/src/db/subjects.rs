//! Where the subject of a photo, its sky and the persons in it are, as models found them. A map is named by the hash of
//! its PNG and stays as long as the photo, since edits and their history name it. What was found last is kept beside the
//! maps, so nobody waits for a model to look at a file it saw already.

use elea_protocol::{PhotoPerson, PhotoPersons, SubjectKind};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use crate::storage::Sha256;

/// What a model said of a photo: the hash of the map, or `None` when there is nothing of the kind in it.
pub type Finding = Option<String>;

fn name_of(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Subject => "subject",
        SubjectKind::Sky => "sky",
        SubjectKind::Person => "person",
        SubjectKind::Everyone => "everyone",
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

/// Keeps what `model` found in the file `source` of a photo: the PNG of a map, or that there is nothing of the kind.
pub fn keep(
    conn: &Connection,
    asset: Uuid,
    kind: SubjectKind,
    model: &str,
    source: &Sha256,
    map: Option<&[u8]>,
) -> rusqlite::Result<Finding> {
    let finding = map.map(|png| keep_map(conn, asset, kind, png)).transpose()?;
    keep_finding(conn, asset, kind, model, source, finding.as_deref())?;
    Ok(finding)
}

/// The persons that `model` found in the file `source` of a photo, unless it is yet to look at it. One that it looked at
/// before there were maps of everyone is looked at again.
pub fn persons(conn: &Connection, asset: Uuid, model: &str, source: &Sha256) -> rusqlite::Result<Option<PhotoPersons>> {
    let persons = found(conn, asset, SubjectKind::Person, model, source)?;
    let Some((_, everyone)) = persons.zip(found(conn, asset, SubjectKind::Everyone, model, source)?) else {
        return Ok(None);
    };
    let mut statement = conn.prepare(
        "SELECT map_sha256, frame_left, frame_top, frame_width, frame_height FROM found_persons \
         WHERE asset_id = ?1 ORDER BY place",
    )?;
    let person = |row: &Row<'_>| {
        let [left, top, width, height] = [row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?];
        Ok(PhotoPerson { map: row.get(0)?, left, top, width, height })
    };
    let persons = statement.query_map([asset.to_string()], person)?.collect::<rusqlite::Result<_>>()?;
    Ok(Some(PhotoPersons { persons, everyone }))
}

/// Keeps the persons that `model` found in the file `source` of a photo: the PNG of the map of each and the left, the top,
/// the width and the height of the frame around them, and the PNG of the map of everyone where there are several.
pub fn keep_persons(
    conn: &Connection,
    asset: Uuid,
    model: &str,
    source: &Sha256,
    persons: &[(Vec<u8>, [f64; 4])],
    everyone: Option<&[u8]>,
) -> rusqlite::Result<PhotoPersons> {
    let id = asset.to_string();
    conn.execute("DELETE FROM found_persons WHERE asset_id = ?1", [&id])?;
    keep_finding(conn, asset, SubjectKind::Person, model, source, None)?;
    let keep = |(place, (png, frame)): (u32, &(Vec<u8>, [f64; 4]))| {
        let map = keep_map(conn, asset, SubjectKind::Person, png)?;
        let [left, top, width, height] = *frame;
        conn.execute(
            "INSERT INTO found_persons (asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (&id, place, &map, left, top, width, height),
        )?;
        Ok(PhotoPerson { map, left, top, width, height })
    };
    let persons = (0..).zip(persons).map(keep).collect::<rusqlite::Result<_>>()?;
    Ok(PhotoPersons { persons, everyone: self::keep(conn, asset, SubjectKind::Everyone, model, source, everyone)? })
}

fn keep_map(conn: &Connection, asset: Uuid, kind: SubjectKind, png: &[u8]) -> rusqlite::Result<String> {
    let sha256 = Sha256::of(png).to_string();
    conn.execute(
        "INSERT INTO subject_maps (asset_id, kind, sha256, content) VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
        (asset.to_string(), name_of(kind), &sha256, png),
    )?;
    Ok(sha256)
}

fn keep_finding(
    conn: &Connection,
    asset: Uuid,
    kind: SubjectKind,
    model: &str,
    source: &Sha256,
    map: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT (asset_id, kind) DO UPDATE SET model = excluded.model, source_sha256 = excluded.source_sha256, \
           map_sha256 = excluded.map_sha256",
        (asset.to_string(), name_of(kind), model, source.to_string(), map),
    )?;
    Ok(())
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

/// Gives `other` the maps of `asset`, for the edits that come along, and what was found, unless it has a finding of its
/// own.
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
    // Only those of the finding that is there now: one of its own may say that there is nobody.
    conn.execute(
        "INSERT INTO found_persons (asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height) \
         SELECT own.asset_id, p.place, p.map_sha256, p.frame_left, p.frame_top, p.frame_width, p.frame_height \
         FROM found_persons p JOIN subject_findings f USING (asset_id, kind) \
           JOIN subject_findings own ON own.asset_id = ?2 AND own.kind = f.kind AND own.model = f.model \
             AND own.source_sha256 = f.source_sha256 \
         WHERE p.asset_id = ?1 ON CONFLICT DO NOTHING",
        (&ids.0, &ids.1),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use SubjectKind::{Everyone, Person, Sky, Subject};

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

    #[tokio::test]
    async fn persons_keep_their_order_and_a_new_look_replaces_them_but_not_their_maps() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut assets = Vec::new();
        for index in 0..3 {
            let file = fixtures::picture(dir.path(), &format!("{index}.jpg"), index);
            assets.push(app.upload(&anna, "photo", &file).await);
        }
        let [asset, other, third] = assets[..] else { panic!("three photos") };

        let checked = app.store().write(move |tx| {
            let (file, newer) = (Sha256::of(b"file"), Sha256::of(b"newer"));
            let person = |map: &[u8], left: f64| (map.to_vec(), [left, 0.25, 0.125, 0.5]);
            let all = [person(b"z", 0.0), person(b"a", 0.5), person(b"m", 0.75)];
            assert_eq!(persons(tx, asset, "m", &file)?, None, "nobody asked yet");
            let found = keep_persons(tx, asset, "m", &file, &all, Some(b"zam"))?;
            let (kept, everyone) = (&found.persons, found.everyone.as_deref().expect("a map"));
            assert_eq!(kept.iter().map(|person| person.left).collect::<Vec<_>>(), [0.0, 0.5, 0.75]);
            assert_eq!(persons(tx, asset, "m", &file)?, Some(found.clone()));
            assert_eq!((persons(tx, asset, "n", &file)?, persons(tx, asset, "m", &newer)?), (None, None));
            assert!(has(tx, asset, Person, &kept[2].map)? && !has(tx, asset, Subject, &kept[2].map)?);

            assert!(has(tx, asset, Everyone, everyone)? && !has(tx, asset, Person, everyone)?);

            let nobody = PhotoPersons { persons: Vec::new(), everyone: None };
            keep_persons(tx, other, "m", &file, &[], None)?;
            keep_persons(tx, third, "m", &newer, &[], None)?;
            assert_eq!(persons(tx, other, "m", &file)?, Some(nobody.clone()), "nobody is an answer as well");
            copy(tx, asset, third)?;
            assert_eq!(persons(tx, third, "m", &newer)?, Some(nobody), "its own finding stays");
            for (kind, map) in [(Person, kept[0].map.as_str()), (Everyone, everyone)] {
                assert!(has(tx, third, kind, map)?, "an edit may name it");
            }
            tx.execute("DELETE FROM subject_findings WHERE asset_id = ?1", [other.to_string()])?;
            copy(tx, asset, other)?;
            assert_eq!(persons(tx, other, "m", &file)?, Some(found.clone()));

            let fewer = keep_persons(tx, asset, "m", &newer, &all[1..2], None)?;
            assert_eq!(persons(tx, asset, "m", &newer)?, Some(fewer.clone()));
            assert_eq!((&fewer.persons[..], fewer.everyone), (&kept[1..2], None));
            for (kind, map) in [(Person, kept[0].map.as_str()), (Everyone, everyone)] {
                assert!(has(tx, asset, kind, map)?, "an edit may name it still");
            }

            tx.execute("DELETE FROM subject_findings WHERE asset_id = ?1 AND kind = 'everyone'", [other.to_string()])?;
            assert_eq!(persons(tx, other, "m", &file)?, None, "looked at before there were maps of everyone");
            Ok::<_, Error>(())
        });
        checked.await.expect("checked");
    }
}
