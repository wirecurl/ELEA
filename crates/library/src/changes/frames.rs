//! The frames users draw around faces, and faces they say are none, applied to what the store shows. A place is in one
//! picture of its photo, by the id of the turn and crop the server drew: in another it would be around something else.

use elea_protocol::FacePlace;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

/// The columns `faces` and `dismissed_faces` share.
pub(crate) const FACE_COLUMNS: &str = "id, asset_id, person_id, server_person_id, left, top, width, height,
    server_left, server_top, server_width, server_height, on_server, is_drawn";

/// Two places that differ less are one, as far as writing them down and reading them again changes them.
const SAME: f64 = 1e-9;

/// Where a face was before a change of its frame and after it; nowhere when the change added or dismissed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct FormerFrame {
    face: String,
    asset: String,
    geometry: Option<String>,
    is_drawn: bool,
    before: Option<FacePlace>,
    after: Option<FacePlace>,
}

impl FormerFrame {
    pub fn of_added(face: &str, asset: &str, place: FacePlace, geometry: Option<&str>) -> Self {
        Self {
            face: face.to_owned(),
            asset: asset.to_owned(),
            geometry: geometry.map(str::to_owned),
            is_drawn: true,
            before: None,
            after: Some(place),
        }
    }

    /// Of a face about to go to `after`; `None` when there is no such face or it is there already.
    pub fn of(transaction: &Transaction<'_>, face: &str, after: Option<FacePlace>) -> rusqlite::Result<Option<Self>> {
        let former = transaction
            .prepare_cached(
                "SELECT f.left, f.top, f.width, f.height, f.asset_id, a.geometry_id, f.is_drawn
                 FROM faces f JOIN assets a ON a.id = f.asset_id WHERE f.id = ?1",
            )?
            .query_row([face], |row| {
                Ok(Self {
                    face: face.to_owned(),
                    asset: row.get(4)?,
                    geometry: row.get(5)?,
                    is_drawn: row.get(6)?,
                    before: Some(read_place(row, 0)?),
                    after,
                })
            })
            .optional()?;
        Ok(former.filter(|former| !are_same(former.before, former.after)))
    }

    pub fn asset(&self) -> &str {
        &self.asset
    }

    /// Puts the face back, as far as nobody moved or named it since.
    pub fn restore(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        let now = transaction
            .prepare_cached("SELECT left, top, width, height, person_id IS NOT NULL FROM faces WHERE id = ?1")?
            .query_row([&self.face], |row| Ok((read_place(row, 0)?, row.get(4)?)))
            .optional()?;
        match (now, self.before) {
            (Some((place, false)), None) if are_same(Some(place), self.after) => dismiss(transaction, &self.face),
            (Some((place, _)), Some(before)) if are_same(Some(place), self.after) => {
                put(transaction, &self.face, before, self.geometry.as_deref())
            }
            (None, Some(before)) if self.after.is_none() => self.bring_back(transaction, before),
            _ => Ok(()),
        }
    }

    /// Shows a dismissed face again, as nobody's until it is said whose it was.
    fn bring_back(&self, transaction: &Transaction<'_>, place: FacePlace) -> rusqlite::Result<()> {
        let sql =
            format!("INSERT INTO faces ({FACE_COLUMNS}) SELECT {FACE_COLUMNS} FROM dismissed_faces WHERE id = ?1");
        if transaction.prepare_cached(&sql)?.execute([&self.face])? > 0 {
            transaction.prepare_cached("UPDATE faces SET person_id = NULL WHERE id = ?1")?.execute([&self.face])?;
            transaction.prepare_cached("DELETE FROM dismissed_faces WHERE id = ?1")?.execute([&self.face])?;
            return Ok(());
        }
        // Gone on the server already, which brings it back once it has the undo.
        add(transaction, &self.face, &self.asset, place, self.geometry.as_deref(), self.is_drawn)
    }
}

/// Shows a face the server does not have, in the picture its place is in alone.
pub(super) fn add(
    transaction: &Transaction<'_>,
    face: &str,
    asset: &str,
    place: FacePlace,
    geometry: Option<&str>,
    is_drawn: bool,
) -> rusqlite::Result<()> {
    let FacePlace { left, top, width, height } = place;
    transaction
        .prepare_cached(
            "INSERT INTO faces (id, asset_id, left, top, width, height, is_drawn, on_server)
             SELECT ?1, id, ?3, ?4, ?5, ?6, ?7, 0 FROM assets WHERE id = ?2 AND geometry_id IS ?8
             ON CONFLICT (id) DO UPDATE SET is_drawn = excluded.is_drawn",
        )?
        .execute(params![face, asset, left, top, width, height, is_drawn, geometry])
        .map(drop)
}

pub(super) fn put(
    transaction: &Transaction<'_>,
    face: &str,
    place: FacePlace,
    geometry: Option<&str>,
) -> rusqlite::Result<()> {
    let FacePlace { left, top, width, height } = place;
    transaction
        .prepare_cached(
            "UPDATE faces SET left = ?2, top = ?3, width = ?4, height = ?5
             WHERE id = ?1 AND asset_id IN (SELECT id FROM assets WHERE geometry_id IS ?6)",
        )?
        .execute(params![face, left, top, width, height, geometry])
        .map(drop)
}

/// Sets a face aside, so nothing that reads faces shows it while it can still come back.
pub(super) fn dismiss(transaction: &Transaction<'_>, face: &str) -> rusqlite::Result<()> {
    let sql = format!(
        "INSERT OR REPLACE INTO dismissed_faces ({FACE_COLUMNS}) SELECT {FACE_COLUMNS} FROM faces WHERE id = ?1"
    );
    transaction.prepare_cached(&sql)?.execute([face])?;
    transaction.prepare_cached("DELETE FROM faces WHERE id = ?1")?.execute([face]).map(drop)
}

/// Reads a place from the four columns that begin at `first`.
pub(crate) fn read_place(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<FacePlace> {
    Ok(FacePlace {
        left: row.get(first)?,
        top: row.get(first + 1)?,
        width: row.get(first + 2)?,
        height: row.get(first + 3)?,
    })
}

fn are_same(one: Option<FacePlace>, other: Option<FacePlace>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => {
            let differences =
                [one.left - other.left, one.top - other.top, one.width - other.width, one.height - other.height];
            differences.iter().all(|difference| difference.abs() < SAME)
        }
        (None, None) => true,
        _ => false,
    }
}
