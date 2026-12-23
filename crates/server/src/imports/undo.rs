//! Taking back what an import brought: its photos and videos go to the trash and its albums go. What was in Elea
//! before stays, with everything the import added to it.

use elea_protocol::ImportState;
use rusqlite::Connection;
use uuid::Uuid;

use super::Stop;
use crate::db;
use crate::db::imports::Over;
use crate::error::Error;
use crate::state::AppState;

/// How many photos and videos one transaction moves to the trash.
const BATCH: u32 = 200;

pub async fn run(state: &AppState, import: Uuid, user: Uuid) -> Result<(), Stop> {
    let mut after = 0;
    loop {
        let last = state
            .change(move |tx| {
                if !db::imports::is(tx, import, ImportState::Undoing)? {
                    return Ok(None);
                }
                let created = db::import_entries::created(tx, import, after, BATCH)?;
                let mut assets = Vec::with_capacity(created.len());
                for &(_, asset) in &created {
                    if is_only_from_here(tx, user, asset)? {
                        assets.push(asset);
                    }
                }
                let now = db::now();
                db::trash::trash(tx, user, &assets, now)?;
                db::import_entries::take_back(tx, import, &assets)?;
                if created.is_empty() {
                    for album in db::imported::own_albums(tx, import)? {
                        db::albums::delete(tx, user, album, now)?;
                    }
                    db::imports::finish(tx, import, Over::Undone, now)?;
                }
                Ok::<_, Error>(created.last().map(|(entry, _)| *entry))
            })
            .await?;
        match last {
            Some(last) => after = last,
            None => return Ok(()),
        }
    }
}

/// Whether nobody else counts on the asset. One that a device or an Immich source has brought as well stays, or it
/// would be missing there for good: they hold it for backed up.
fn is_only_from_here(conn: &Connection, user: Uuid, asset: Uuid) -> Result<bool, Error> {
    Ok(db::assets::location(conn, user, asset)?.is_some_and(|location| !location.trashed)
        && !db::keys::has_any(conn, asset)?)
}
