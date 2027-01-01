//! Going back to a snapshot: the library takes the state it had then, in one transaction on the running database.
//!
//! The snapshot decides about the library: which assets there are and in which library, their captions, favourites,
//! corrections, edits and trims with their history, presets, stacks, albums, people and pins, the shared library with
//! its members, and the trash. The present decides about everything that lets somebody in or belongs to the running
//! server: accounts, passwords, sessions, devices, invitations, sign-in providers, settings, import sources, imports,
//! uploads in progress, what guests sent and nobody decided about, and jobs with what of them is paused. So going back
//! never lets anybody in who was locked out since.
//!
//! An album is as its owner had it then, but the present decides whom it is shared with and what these members added:
//! nobody gets back into an album, and no member's photo that they or somebody else took out. Sharing with a member ends
//! where the album would show them a photo it does not show them now, as a link does. What a smart album shows depends on
//! everything that goes back, so sharing one and its links end in any case.
//!
//! What somebody hid from themselves then or hides now is hidden, so going back shows nobody what they put away.
//!
//! No original is deleted. Assets that arrived after the snapshot stay; those the snapshot lists whose files were
//! deleted for good since are left out, and their owners' devices sign in again and send them if they still can.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use elea_protocol::SnapshotChanges;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::RestoreError;
use crate::db;
use crate::db::removals::Removal;
use crate::jobs::{self, CutVideo, DrawEdit, Job, Priority};
use crate::storage::Sha256;

/// The name the snapshot is attached under, beside the running database, which is `main`.
pub(super) const ATTACHED: &str = "snapshot";

/// What going back needs to know besides the two databases.
#[derive(Debug, Clone)]
pub(super) struct Input {
    /// When the snapshot was made.
    pub made_at: i64,
    /// Originals the present no longer refers to and that are missing or damaged. The caller looks before, as nothing may
    /// wait for a share while it holds the database. One that is let go only after that stays another day.
    pub damaged: HashSet<Sha256>,
    pub now: i64,
}

/// The originals the snapshot refers to and the present does not.
pub(super) fn dropped_since(conn: &Connection) -> rusqlite::Result<Vec<(Sha256, u64)>> {
    let mut statement = conn.prepare(
        "SELECT sha256, size FROM snapshot.blobs WHERE sha256 NOT IN (SELECT sha256 FROM main.blobs) ORDER BY sha256",
    )?;
    statement.query_map([], |row| Ok((db::assets::sha256(row, 0)?, db::unsigned(1, row.get(1)?)?)))?.collect()
}

/// Works out in temporary tables what becomes of every asset, and counts it. Changes nothing.
///
/// - `back_gone`: assets of the snapshot none of whose files is left.
/// - `back_since`: assets the snapshot does not have, with the library they go to. `deleted` marks those that were
///   there before the snapshot was made and deleted by then, which only going back brought to the present.
/// - `back_links`: album links that end.
/// - `back_shares`: members whose share of an album ends.
/// - `back_entries`: what members added to albums that would show again to others and is taken out.
/// - `back_devices`: devices that sent files of `back_gone`.
pub(super) fn plan(conn: &Connection, input: &Input) -> Result<SnapshotChanges, RestoreError> {
    check_related(conn)?;
    conn.execute_batch(
        "CREATE TEMP TABLE back_lost (sha256 TEXT PRIMARY KEY) WITHOUT ROWID; \
         CREATE TEMP TABLE back_gone (id TEXT PRIMARY KEY) WITHOUT ROWID; \
         CREATE TEMP TABLE back_since (id TEXT PRIMARY KEY, library_id TEXT NOT NULL, holder TEXT NOT NULL, \
           deleted INTEGER NOT NULL) WITHOUT ROWID; \
         CREATE TEMP TABLE back_links (id TEXT PRIMARY KEY) WITHOUT ROWID; \
         CREATE TEMP TABLE back_shares (album_id TEXT, user_id TEXT, PRIMARY KEY (album_id, user_id)) WITHOUT ROWID; \
         CREATE TEMP TABLE back_entries (album_id TEXT, asset_id TEXT, PRIMARY KEY (album_id, asset_id)) WITHOUT ROWID; \
         CREATE TEMP TABLE back_devices (id TEXT PRIMARY KEY) WITHOUT ROWID;",
    )?;
    let mut lost = conn.prepare("INSERT INTO back_lost (sha256) VALUES (?1)")?;
    for (sha256, _) in dropped_since(conn)? {
        if input.damaged.contains(&sha256) {
            lost.execute([sha256.to_string()])?;
        }
    }
    drop(lost);
    conn.execute(
        "INSERT INTO back_gone SELECT asset_id FROM snapshot.resources \
         WHERE asset_id NOT IN (SELECT id FROM main.assets) GROUP BY asset_id \
         HAVING sum(blob_sha256 NOT IN (SELECT sha256 FROM back_lost)) = 0",
        [],
    )?;
    // What came into the shared library since stays there only if nobody sees it who does not see it now.
    let shared: Option<String> = conn
        .query_row(
            "SELECT s.id FROM snapshot.libraries s JOIN main.libraries l ON l.id = s.id WHERE s.kind = 'shared' \
             AND NOT EXISTS (SELECT 1 FROM snapshot.library_members m WHERE m.library_id = s.id AND m.user_id NOT IN \
               (SELECT user_id FROM main.library_members WHERE library_id = s.id))",
            [],
            |row| row.get(0),
        )
        .optional()?;
    conn.execute(
        "INSERT INTO back_since \
         SELECT a.id, \
           CASE WHEN l.kind = 'personal' THEN l.id \
             WHEN l.id = ?1 AND EXISTS (SELECT 1 FROM snapshot.library_members m \
               WHERE m.library_id = ?1 AND m.user_id = a.contributor_id) THEN l.id \
             ELSE (SELECT p.id FROM main.libraries p WHERE p.kind = 'personal' AND p.owner_id = a.contributor_id) END, \
           coalesce(l.owner_id, a.contributor_id), a.created_at < ?2 \
         FROM main.assets a JOIN main.libraries l ON l.id = a.library_id \
         WHERE a.id NOT IN (SELECT id FROM snapshot.assets)",
        params![shared, input.made_at],
    )?;
    // The same files in another asset the holder gets back, such as what they took along when they left the shared
    // library, or a photo sent again after it was deleted.
    conn.execute(
        "DELETE FROM back_since WHERE id IN (SELECT n.id FROM back_since n JOIN main.assets a ON a.id = n.id \
         WHERE NOT EXISTS (SELECT 1 FROM main.resources r WHERE r.asset_id = n.id AND NOT EXISTS ( \
           SELECT 1 FROM snapshot.resources s JOIN snapshot.assets o ON o.id = s.asset_id \
             JOIN snapshot.library_members m ON m.library_id = o.library_id AND m.user_id = n.holder \
           WHERE s.blob_sha256 = r.blob_sha256 AND o.id NOT IN (SELECT id FROM back_gone) \
             AND (o.trashed_at IS NULL OR a.trashed_at IS NOT NULL))))",
        [],
    )?;
    conn.execute(
        "INSERT INTO back_links SELECT l.id FROM main.album_links l JOIN main.albums al ON al.id = l.album_id \
         WHERE al.id NOT IN (SELECT id FROM snapshot.albums) OR al.rule IS NOT NULL OR EXISTS ( \
           SELECT 1 FROM snapshot.album_assets e JOIN snapshot.assets a ON a.id = e.asset_id \
             JOIN snapshot.library_members m ON m.library_id = a.library_id AND m.user_id = al.user_id \
           WHERE e.album_id = al.id AND a.trashed_at IS NULL AND a.id NOT IN (SELECT id FROM back_gone) \
             AND NOT EXISTS (SELECT 1 FROM main.album_assets e2 JOIN main.assets a2 ON a2.id = e2.asset_id \
               JOIN main.library_members m2 ON m2.library_id = a2.library_id AND m2.user_id = al.user_id \
               WHERE e2.album_id = al.id AND e2.asset_id = a.id AND a2.trashed_at IS NULL)) \
         OR EXISTS (SELECT 1 FROM main.album_assets e JOIN main.edits d ON d.asset_id = e.asset_id \
           JOIN snapshot.assets a ON a.id = e.asset_id \
           WHERE e.album_id = al.id AND d.settings IS NOT \
             (SELECT s.settings FROM snapshot.edits s WHERE s.asset_id = e.asset_id)) \
         OR EXISTS (SELECT 1 FROM main.album_assets e JOIN main.trims t ON t.asset_id = e.asset_id \
           JOIN snapshot.assets a ON a.id = e.asset_id \
           WHERE e.album_id = al.id AND (t.start_ms, t.end_ms) IS NOT \
             (SELECT s.start_ms, s.end_ms FROM snapshot.trims s WHERE s.asset_id = e.asset_id))",
        [],
    )?;
    shares(conn)?;
    conn.execute(
        "INSERT INTO back_devices SELECT DISTINCT k.scope FROM snapshot.asset_keys k JOIN main.devices d ON d.id = k.scope \
         WHERE k.kind = 'device_local' AND d.revoked_at IS NULL AND k.asset_id IN (SELECT id FROM back_gone)",
        [],
    )?;
    count(conn)
}

/// Finds the shares that end and what members added that goes. A photo counts as shown again when it is outside the
/// trash and in a library of who added it afterwards but not now, and when its edit or trim changes, which may have cut
/// something off.
fn shares(conn: &Connection) -> rusqlite::Result<()> {
    let edit_changes = "(EXISTS (SELECT 1 FROM main.edits d WHERE d.asset_id = e.asset_id AND d.settings IS NOT \
           (SELECT s.settings FROM snapshot.edits s WHERE s.asset_id = e.asset_id)) \
         OR EXISTS (SELECT 1 FROM main.trims t WHERE t.asset_id = e.asset_id AND (t.start_ms, t.end_ms) IS NOT \
           (SELECT s.start_ms, s.end_ms FROM snapshot.trims s WHERE s.asset_id = e.asset_id)))";
    let shown_then = "a.trashed_at IS NULL AND a.id NOT IN (SELECT id FROM back_gone) \
         AND EXISTS (SELECT 1 FROM snapshot.library_members m WHERE m.library_id = a.library_id AND m.user_id = e.added_by)";
    let shown_now = "EXISTS (SELECT 1 FROM main.album_assets n JOIN main.assets b ON b.id = n.asset_id \
           JOIN main.library_members m ON m.library_id = b.library_id AND m.user_id = n.added_by \
           JOIN main.users u ON u.id = n.added_by \
         WHERE n.album_id = e.album_id AND n.asset_id = e.asset_id AND b.trashed_at IS NULL AND u.disabled_at IS NULL)";
    conn.execute(
        &format!(
            "INSERT INTO back_shares SELECT p.album_id, p.user_id FROM main.album_members p \
               JOIN main.albums al ON al.id = p.album_id \
             WHERE al.id NOT IN (SELECT id FROM snapshot.albums) OR al.rule IS NOT NULL OR EXISTS ( \
               SELECT 1 FROM snapshot.album_assets e JOIN snapshot.assets a ON a.id = e.asset_id \
               WHERE e.album_id = al.id AND e.added_by = al.user_id AND {shown_then} \
                 AND (NOT {shown_now} OR {edit_changes}) \
                 AND NOT EXISTS (SELECT 1 FROM snapshot.library_members o \
                   WHERE o.library_id = a.library_id AND o.user_id = p.user_id))"
        ),
        [],
    )?;
    conn.execute(
        &format!(
            "INSERT INTO back_entries SELECT e.album_id, e.asset_id FROM main.album_assets e \
               JOIN main.albums al ON al.id = e.album_id AND al.user_id <> e.added_by \
               JOIN snapshot.assets a ON a.id = e.asset_id \
             WHERE {shown_then} AND (NOT {shown_now} OR {edit_changes})"
        ),
        [],
    )?;
    Ok(())
}

/// Refuses a snapshot of another library, whose accounts are other people's.
fn check_related(conn: &Connection) -> Result<(), RestoreError> {
    let related: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM snapshot.users WHERE id IN (SELECT id FROM main.users)) \
         AND NOT EXISTS (SELECT 1 FROM snapshot.users s JOIN main.users u ON u.username = s.username WHERE u.id <> s.id)",
        [],
        |row| row.get(0),
    )?;
    if related { Ok(()) } else { Err(RestoreError::OtherLibrary) }
}

fn count(conn: &Connection) -> Result<SnapshotChanges, RestoreError> {
    let one = |sql: &str| conn.query_row(sql, [], |row| db::unsigned(0, row.get(0)?));
    let names =
        |sql: &str| conn.prepare(sql)?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>();
    Ok(SnapshotChanges {
        photos_back: one("SELECT count(*) FROM snapshot.assets s LEFT JOIN main.assets a ON a.id = s.id \
             WHERE s.trashed_at IS NULL AND s.primary_resource_id IS NOT NULL AND s.id NOT IN (SELECT id FROM back_gone) \
               AND (a.id IS NULL OR a.trashed_at IS NOT NULL)")?,
        photos_since: one("SELECT count(*) FROM back_since n JOIN main.assets a ON a.id = n.id \
             WHERE NOT n.deleted AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL")?,
        photos_changed: one("SELECT count(*) FROM snapshot.assets s JOIN main.assets a ON a.id = s.id \
             WHERE s.trashed_at IS NULL AND a.trashed_at IS NULL AND s.primary_resource_id IS NOT NULL AND (\
               (s.library_id, s.caption, s.favourite, s.archived, s.captured_local, s.captured_offset, s.latitude, \
                s.longitude, s.display, (SELECT settings FROM snapshot.edits WHERE asset_id = s.id), \
                (SELECT start_ms || '-' || end_ms FROM snapshot.trims WHERE asset_id = s.id), \
                (SELECT group_concat(version || char(10) || settings, char(10)) FROM (SELECT version, settings FROM snapshot.edit_history \
                   WHERE asset_id = s.id AND version IS NOT NULL ORDER BY version))) IS NOT \
               (a.library_id, a.caption, a.favourite, a.archived, a.captured_local, a.captured_offset, a.latitude, \
                a.longitude, a.display, (SELECT settings FROM main.edits WHERE asset_id = a.id), \
                (SELECT start_ms || '-' || end_ms FROM main.trims WHERE asset_id = a.id), \
                (SELECT group_concat(version || char(10) || settings, char(10)) FROM (SELECT version, settings FROM main.edit_history \
                   WHERE asset_id = a.id AND version IS NOT NULL ORDER BY version))) \
             OR (s.id NOT IN (SELECT asset_id FROM snapshot.asset_labels_pending) AND \
               ((SELECT nullif(rating, 0) FROM snapshot.asset_ratings WHERE asset_id = s.id), \
                (SELECT group_concat(key, char(10)) FROM snapshot.asset_keywords WHERE asset_id = s.id AND belongs = 1)) IS NOT \
               ((SELECT nullif(rating, 0) FROM main.asset_ratings WHERE asset_id = a.id), \
                (SELECT group_concat(key, char(10)) FROM main.asset_keywords WHERE asset_id = a.id AND belongs = 1))))")?,
        photos_trashed: one("SELECT (SELECT count(*) FROM snapshot.assets s JOIN main.assets a ON a.id = s.id \
               WHERE s.trashed_at IS NOT NULL AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL) \
             + (SELECT count(*) FROM back_since n JOIN main.assets a ON a.id = n.id \
               WHERE n.deleted AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL)")?,
        photos_lost: one(
            "SELECT count(*) FROM snapshot.assets WHERE id IN (SELECT id FROM back_gone) AND trashed_at IS NULL",
        )?,
        albums_back: one("SELECT count(*) FROM snapshot.albums WHERE id NOT IN (SELECT id FROM main.albums)")?,
        albums_undone: one("SELECT count(*) FROM main.albums WHERE id NOT IN (SELECT id FROM snapshot.albums)")?,
        links_ended: one("SELECT count(*) FROM back_links")?,
        shares_ended: one("SELECT count(*) FROM back_shares")?,
        devices_signed_out: one("SELECT count(*) FROM back_devices")?,
        members_back: names(
            "SELECT coalesce(u.name, s.name) AS name FROM snapshot.library_members m \
               JOIN snapshot.libraries l ON l.id = m.library_id JOIN snapshot.users s ON s.id = m.user_id \
               LEFT JOIN main.users u ON u.id = m.user_id \
             WHERE l.kind = 'shared' AND m.user_id NOT IN (SELECT n.user_id FROM main.library_members n \
               JOIN main.libraries k ON k.id = n.library_id WHERE k.kind = 'shared') ORDER BY name, m.user_id",
        )?,
        members_out: names(
            "SELECT u.name FROM main.library_members m JOIN main.libraries l ON l.id = m.library_id \
               JOIN main.users u ON u.id = m.user_id \
             WHERE l.kind = 'shared' AND m.user_id NOT IN (SELECT n.user_id FROM snapshot.library_members n \
               JOIN snapshot.libraries k ON k.id = n.library_id WHERE k.kind = 'shared') ORDER BY u.name, u.id",
        )?,
    })
}

/// Goes back, in the caller's transaction on the running database. Each contributor gets an album called
/// `album_name` with what arrived from them since.
pub(super) fn go(conn: &Connection, input: &Input, album_name: &str) -> Result<SnapshotChanges, RestoreError> {
    // Rows go in in any order; the commit checks that every reference holds.
    conn.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let changes = plan(conn, input)?;
    let now = input.now;
    users(conn)?;
    raws_redrawn_since(conn)?;
    let to_render = to_render(conn)?;
    let to_refresh = ids(
        conn,
        "SELECT DISTINCT r.asset_id FROM main.resources r JOIN snapshot.assets s ON s.id = r.asset_id \
         WHERE NOT EXISTS (SELECT 1 FROM snapshot.resources o WHERE o.asset_id = r.asset_id \
           AND o.blob_sha256 = r.blob_sha256)",
    )?;
    let faces_deleted: bool = conn.query_row(
        "SELECT NOT faces_enabled AND NOT EXISTS (SELECT 1 FROM main.faces WHERE vector IS NOT NULL) \
           AND NOT EXISTS (SELECT 1 FROM main.face_scans) FROM main.settings",
        [],
        |row| row.get(0),
    )?;
    let texts_deleted: bool = conn.query_row(
        "SELECT NOT text_recognition_enabled AND NOT EXISTS (SELECT 1 FROM main.photo_texts) FROM main.settings",
        [],
        |row| row.get(0),
    )?;
    forget_replaced(conn)?;
    libraries(conn)?;
    let hidden_now = hidden_files(conn)?;
    assets(conn, now)?;
    let to_draw = edits(conn)?;
    let to_cut = trims(conn)?;
    edit_history(conn)?;
    albums(conn)?;
    imports(conn)?;
    people(conn)?;
    copy(conn, "pins", "1")?;
    copy(conn, "trips", "1")?;
    said_about_photos(conn)?;
    sent_again(conn, now)?;
    let mut bursts = bursts(conn)?;
    for asset in &to_refresh {
        let refreshed = db::assets::refresh(conn, *asset)?;
        let of_asset = [refreshed.old_burst, refreshed.new_burst];
        bursts.extend(of_asset.into_iter().flatten().map(|burst| (refreshed.library, burst)));
    }
    for (library, burst) in bursts {
        db::stacks::restack_burst(conn, library, &burst, now)?;
    }
    hide(conn, &hidden_now)?;
    if faces_deleted {
        db::faces::delete_derived(conn, now)?;
    }
    if texts_deleted {
        db::texts::forget_all(conn)?;
    }
    let people = ids(conn, "SELECT id FROM main.people")?;
    db::people::settle(conn, people, now)?;
    since_albums(conn, album_name, now)?;
    files(conn, now)?;
    for asset in to_render.iter().chain(&to_refresh) {
        db::traits::settle(conn, *asset)?;
        jobs::enqueue_derived(conn, *asset, Priority::Backlog).map_err(internal)?;
    }
    for asset in to_draw {
        jobs::enqueue(conn, &Job::DrawEdit(DrawEdit { asset }), Priority::Backlog).map_err(internal)?;
    }
    for asset in to_cut {
        jobs::enqueue(conn, &Job::CutVideo(CutVideo { asset }), Priority::Backlog).map_err(internal)?;
    }
    for job in [
        Job::RemoveFiles,
        Job::FindPlaces,
        Job::FindTraits,
        Job::FindRawsToRedraw,
        Job::ReadLabels,
        Job::FindDuplicates,
        Job::Embed,
        Job::FindFaces,
        Job::ReadTexts,
        Job::SortContents,
        Job::ReadCodes,
    ] {
        jobs::enqueue(conn, &job, Priority::Backlog).map_err(internal)?;
    }
    let ahead: i64 = conn.query_row("SELECT value FROM snapshot.sequence", [], |row| row.get(0))?;
    db::sync::start_over(conn, ahead)?;
    conn.execute_batch(
        "DROP TABLE temp.back_lost; DROP TABLE temp.back_gone; DROP TABLE temp.back_since; \
         DROP TABLE temp.back_links; DROP TABLE temp.back_shares; DROP TABLE temp.back_entries; \
         DROP TABLE temp.back_devices;",
    )?;
    Ok(changes)
}

fn internal(error: crate::error::Error) -> RestoreError {
    RestoreError::Other(error.into())
}

fn ids(conn: &Connection, sql: &str) -> rusqlite::Result<Vec<Uuid>> {
    conn.prepare(sql)?.query_map([], |row| db::uuid(row, 0))?.collect()
}

/// The columns of `table`, quoted.
fn columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT name FROM pragma_table_info(?1, 'main')")?;
    statement.query_map([table], |row| Ok(format!("\"{}\"", row.get::<_, String>(0)?)))?.collect()
}

/// Copies the rows `s` of the snapshot's `table` that meet `condition`; one that is there already stays as it is.
fn copy(conn: &Connection, table: &str, condition: &str) -> rusqlite::Result<()> {
    let columns = columns(conn, table)?.join(", ");
    conn.execute(
        &format!(
            "INSERT INTO main.{table} ({columns}) SELECT {columns} FROM snapshot.{table} AS s WHERE {condition} \
             ON CONFLICT DO NOTHING"
        ),
        [],
    )?;
    Ok(())
}

/// Like [`copy`] for a table with an `id`, giving a row that is there already the values of the snapshot.
fn copy_over(conn: &Connection, table: &str, condition: &str) -> rusqlite::Result<()> {
    let columns = columns(conn, table)?;
    let set: Vec<String> = columns
        .iter()
        .filter(|column| *column != "\"id\"")
        .map(|column| format!("{column} = excluded.{column}"))
        .collect();
    let (columns, set) = (columns.join(", "), set.join(", "));
    conn.execute(
        &format!(
            "INSERT INTO main.{table} ({columns}) SELECT {columns} FROM snapshot.{table} AS s WHERE {condition} \
             ON CONFLICT (id) DO UPDATE SET {set}"
        ),
        [],
    )?;
    Ok(())
}

/// Accounts are never deleted, so the snapshot knows one the present does not only when the present comes from an
/// older backup. Such an account comes back with its ways to sign in.
fn users(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TEMP TABLE back_users AS SELECT id FROM snapshot.users WHERE id NOT IN (SELECT id FROM main.users)",
    )?;
    copy(conn, "users", "s.id IN (SELECT id FROM back_users)")?;
    copy(conn, "libraries", "s.kind = 'personal' AND s.owner_id IN (SELECT id FROM back_users)")?;
    copy(
        conn,
        "library_members",
        "s.user_id IN (SELECT id FROM back_users) AND s.library_id IN (SELECT id FROM main.libraries WHERE kind = 'personal')",
    )?;
    copy(conn, "passkeys", "s.user_id IN (SELECT id FROM back_users)")?;
    copy(
        conn,
        "oidc_identities",
        "s.user_id IN (SELECT id FROM back_users) AND s.provider_id IN (SELECT id FROM main.oidc_providers)",
    )?;
    conn.execute_batch("DROP TABLE temp.back_users")
}

/// Lists in `back_raws` the photos that nobody had edited then and whose RAWs were drawn anew since. Those stay so.
fn raws_redrawn_since(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TEMP TABLE back_raws AS SELECT a.id, r.redrawn_at FROM main.assets a \
           LEFT JOIN main.raw_redraws r ON r.asset_id = a.id \
           WHERE a.raw_process = 2 AND a.id IN (SELECT asset_id FROM snapshot.raw_redraws WHERE redrawn_at IS NULL)",
    )
}

/// How the RAWs of photos are developed is as it was, except for those of `back_raws`.
fn raws(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "UPDATE main.assets SET raw_process = 2 WHERE id IN (SELECT id FROM back_raws); \
         DELETE FROM main.raw_redraws WHERE asset_id NOT IN (SELECT id FROM back_since); \
         INSERT INTO main.raw_redraws (asset_id, state, redrawn_at) \
           SELECT id, 'redrawn', redrawn_at FROM back_raws WHERE redrawn_at IS NOT NULL; \
         INSERT INTO main.raw_redraws (asset_id, state, redrawn_at) \
           SELECT asset_id, iif(redrawn_at IS NULL, 'unknown', 'redrawn'), redrawn_at FROM snapshot.raw_redraws \
           WHERE asset_id IN (SELECT id FROM main.assets) AND asset_id NOT IN (SELECT id FROM back_raws); \
         DROP TABLE temp.back_raws;",
    )
}

/// Assets whose thumbnail and preview are missing or show something else, once the snapshot's rows are in place, be it
/// another file or the RAW as it was developed then.
fn to_render(conn: &Connection) -> rusqlite::Result<Vec<Uuid>> {
    ids(
        conn,
        "SELECT s.id FROM snapshot.assets s LEFT JOIN main.assets a ON a.id = s.id \
         WHERE s.primary_resource_id IS NOT NULL AND s.id NOT IN (SELECT id FROM back_gone) \
           AND (a.id IS NULL OR a.thumbhash IS NULL OR a.display <> s.display \
             OR a.raw_process <> s.raw_process AND a.id NOT IN (SELECT id FROM back_raws))",
    )
}

/// Empties the tables whose rows all come from the snapshot, and the notes how to undo changes made since. The pictures of
/// edits go where the RAW they start from was developed in another way.
fn forget_replaced(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM main.trash_notice_assets; DELETE FROM main.trash_notices; \
         DELETE FROM main.duplicate_members; DELETE FROM main.duplicate_groups; DELETE FROM main.duplicate_checks; \
         DELETE FROM main.people_alike; DELETE FROM main.people_apart; \
         DELETE FROM main.face_rejections; DELETE FROM main.face_former_people; DELETE FROM main.face_scans; \
         DELETE FROM main.faces; DELETE FROM main.people; DELETE FROM main.person_successors; \
         DELETE FROM main.people_edit_faces; DELETE FROM main.people_edit_people; \
         DELETE FROM main.people_edit_places; DELETE FROM main.people_edit_former_people; \
         DELETE FROM main.dismissed_faces WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.people_edit_rejections; DELETE FROM main.people_edit_apart; DELETE FROM main.people_edits; \
         DELETE FROM main.replaced_corrections; DELETE FROM main.replaced_album_entries; \
         DELETE FROM main.edit_history WHERE asset_id NOT IN (SELECT id FROM back_since); DELETE FROM main.presets; \
         DELETE FROM main.trim_history WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.pins; \
         DELETE FROM main.edits WHERE asset_id IN (SELECT a.id FROM main.assets a \
           JOIN snapshot.assets s ON s.id = a.id JOIN snapshot.edits e ON e.asset_id = a.id \
           WHERE a.raw_process <> s.raw_process); \
         UPDATE main.assets SET stack_id = NULL WHERE stack_id IS NOT NULL; DELETE FROM main.stacks;",
    )
}

/// The shared library and its members as they were. Pending invitations and rules stay for those they still fit.
fn libraries(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM main.library_members WHERE library_id IN (SELECT id FROM main.libraries WHERE kind = 'shared'); \
         DELETE FROM main.libraries \
           WHERE kind = 'shared' AND id NOT IN (SELECT id FROM snapshot.libraries WHERE kind = 'shared');",
    )?;
    copy_over(conn, "libraries", "s.kind = 'shared'")?;
    copy(conn, "library_members", "s.library_id IN (SELECT id FROM main.libraries WHERE kind = 'shared')")?;
    conn.execute_batch(
        "DELETE FROM main.library_invitations AS i WHERE library_id NOT IN (SELECT id FROM main.libraries) OR EXISTS \
           (SELECT 1 FROM main.library_members m WHERE m.library_id = i.library_id AND m.user_id = i.user_id); \
         DELETE FROM main.contribution_rules WHERE user_id NOT IN (SELECT m.user_id FROM main.library_members m \
           JOIN main.libraries l ON l.id = m.library_id WHERE l.kind = 'shared');",
    )
}

fn assets(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TEMP TABLE back_shown AS SELECT a.id, a.thumbhash, a.phash FROM main.assets a \
           JOIN snapshot.assets s ON s.id = a.id WHERE a.display = s.display AND a.thumbhash IS NOT NULL; \
         CREATE TEMP TABLE back_dropped AS SELECT id FROM main.assets \
           WHERE id NOT IN (SELECT id FROM snapshot.assets) AND id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.album_assets AS e WHERE asset_id IN (SELECT id FROM back_dropped) \
           OR (album_id, asset_id) IN (SELECT album_id, asset_id FROM back_entries) \
           OR (asset_id NOT IN (SELECT id FROM back_since) \
             AND added_by = (SELECT user_id FROM main.albums WHERE id = e.album_id)); \
         DELETE FROM main.asset_keys WHERE asset_id IN (SELECT id FROM back_dropped); \
         DELETE FROM main.immich_applied WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.imported_fields WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.imported_album_assets WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.embeddings WHERE asset_id IN (SELECT id FROM back_dropped); \
         DELETE FROM main.photo_texts WHERE asset_id IN (SELECT id FROM back_dropped); \
         DELETE FROM main.resources WHERE asset_id IN (SELECT id FROM back_dropped); \
         DELETE FROM main.assets WHERE id IN (SELECT id FROM back_dropped);",
    )?;
    copy(
        conn,
        "blobs",
        "EXISTS (SELECT 1 FROM snapshot.resources r WHERE r.blob_sha256 = s.sha256 \
           AND r.asset_id NOT IN (SELECT id FROM back_gone))",
    )?;
    copy_over(conn, "assets", "s.id NOT IN (SELECT id FROM back_gone)")?;
    // What the server knows about a file only grew since, so rows that are there stay.
    copy(conn, "resources", "s.asset_id NOT IN (SELECT id FROM back_gone)")?;
    copy(conn, "sidecars", "s.resource_id IN (SELECT id FROM main.resources)")?;
    conn.execute_batch(
        "UPDATE main.assets SET primary_resource_id = (SELECT r.id FROM snapshot.resources s \
             JOIN main.resources r ON r.asset_id = s.asset_id AND r.blob_sha256 = s.blob_sha256 \
             WHERE s.id = main.assets.primary_resource_id) \
           WHERE primary_resource_id IS NOT NULL AND primary_resource_id NOT IN (SELECT id FROM main.resources); \
         UPDATE main.assets SET thumbhash = b.thumbhash, phash = b.phash FROM temp.back_shown b \
           WHERE main.assets.id = b.id; \
         UPDATE main.assets SET library_id = n.library_id FROM temp.back_since n WHERE main.assets.id = n.id; \
         DROP TABLE temp.back_shown;",
    )?;
    // The time in the trash starts anew, so going back never leads straight to deleting for good.
    conn.execute(
        "UPDATE main.assets SET trashed_at = ?1, trashed_by = coalesce(trashed_by, contributor_id) \
         WHERE trashed_at IS NOT NULL OR id IN (SELECT id FROM back_since WHERE deleted)",
        [now],
    )?;
    // The numbers of places are those of one version of their list.
    let same_places: bool = conn.query_row(
        "SELECT (SELECT version FROM main.place_dataset) IS (SELECT version FROM snapshot.place_dataset)",
        [],
        |row| row.get(0),
    )?;
    let outdated = if same_places { "NOT IN (SELECT id FROM main.places)" } else { "IS NOT NULL" };
    conn.execute(
        &format!(
            "UPDATE main.assets SET place_id = NULL, place_checked = 0 \
             WHERE id IN (SELECT id FROM snapshot.assets) AND place_id {outdated}"
        ),
        [],
    )?;
    copy(conn, "asset_traits_pending", "s.asset_id IN (SELECT id FROM main.assets)")?;
    copy(conn, "embeddings", "s.asset_id IN (SELECT id FROM main.assets)")?;
    // Under ids of their own, as those of the snapshot may belong to other photos by now.
    conn.execute(
        "INSERT INTO main.photo_texts (asset_id, model, lines, words, joined, created_at) \
         SELECT asset_id, model, lines, words, joined, created_at FROM snapshot.photo_texts \
         WHERE asset_id IN (SELECT id FROM main.assets) \
           AND asset_id NOT IN (SELECT asset_id FROM main.photo_texts)",
        [],
    )?;
    raws(conn)?;
    labels(conn)?;
    traits(conn)
}

/// The stars, the keywords and where captions come from. Files that came since say theirs anew, below what members say in the snapshot.
fn labels(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM main.asset_ratings WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.asset_keywords WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.caption_origins WHERE asset_id NOT IN (SELECT id FROM back_since); \
         INSERT INTO main.asset_labels_pending (asset_id) \
           SELECT DISTINCT r.asset_id FROM main.resources r \
             WHERE r.asset_id IN (SELECT id FROM snapshot.assets) \
               AND r.id NOT IN (SELECT id FROM snapshot.resources) ON CONFLICT DO NOTHING;",
    )?;
    for table in ["asset_ratings", "asset_keywords", "caption_origins", "asset_labels_pending"] {
        copy(conn, table, "s.asset_id IN (SELECT id FROM main.assets)")?;
    }
    Ok(())
}

/// What the files of photos say they are, what members say they show, and what was found in them. What the present found
/// looking at a photo stands, as that takes long.
fn traits(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM main.content_choices WHERE asset_id NOT IN (SELECT id FROM back_since); \
         DELETE FROM main.asset_traits WHERE asset_id NOT IN (SELECT id FROM back_since) \
           AND trait IN ('document', 'receipt', 'handwriting', 'illustration');",
    )?;
    let asset = "s.asset_id IN (SELECT id FROM main.assets)";
    for table in ["asset_traits", "content_choices", "photo_contents", "photo_codes"] {
        copy(conn, table, asset)?;
    }
    conn.execute_batch(
        "DELETE FROM main.asset_traits WHERE trait = 'qr_code' \
           AND asset_id IN (SELECT asset_id FROM main.photo_codes WHERE codes IS NULL OR codes = '[]'); \
         INSERT INTO main.asset_traits (trait, asset_id) \
           SELECT 'qr_code', asset_id FROM main.photo_codes WHERE codes <> '[]' ON CONFLICT DO NOTHING;",
    )?;
    let known = "SELECT asset_id FROM main.photo_contents UNION SELECT asset_id FROM main.content_choices";
    db::contents::settle(conn, &ids(conn, known)?)
}

/// The edits of photos the snapshot has, and those of which there is something to draw or to remove. A photo shows what
/// it did until its edit is drawn anew, since the pictures the snapshot knows may be gone. Those that start from sensor
/// data are drawn as they were then, and the maps of subjects stay, those found since included.
fn edits(conn: &Connection) -> rusqlite::Result<Vec<Uuid>> {
    let blobs = "(SELECT sha256 FROM main.blobs)";
    copy(conn, "light_origins", &format!("s.raw_sha256 IN {blobs} AND s.picture_sha256 IN {blobs}"))?;
    for table in ["subject_maps", "subject_findings"] {
        copy(conn, table, "s.asset_id IN (SELECT id FROM main.assets)")?;
    }
    // Those of a finding from then are not among those of one since.
    copy(
        conn,
        "found_persons",
        "EXISTS (SELECT 1 FROM snapshot.subject_findings t JOIN main.subject_findings m USING (asset_id, kind, model, \
           source_sha256) WHERE t.asset_id = s.asset_id AND t.kind = s.kind)",
    )?;
    let changed = ids(
        conn,
        "SELECT a.id FROM snapshot.assets a JOIN main.assets m ON m.id = a.id \
           LEFT JOIN snapshot.edits s ON s.asset_id = a.id LEFT JOIN main.edits e ON e.asset_id = a.id \
         WHERE s.settings IS NOT e.settings OR s.style IS NOT e.style",
    )?;
    conn.execute(
        "DELETE FROM main.edits WHERE asset_id IN (SELECT id FROM snapshot.assets) \
           AND asset_id NOT IN (SELECT asset_id FROM snapshot.edits)",
        [],
    )?;
    conn.execute(
        "INSERT INTO main.edits (asset_id, settings, style, state) \
           SELECT asset_id, settings, style, 'pending' FROM snapshot.edits \
           WHERE asset_id IN (SELECT id FROM main.assets) \
         ON CONFLICT (asset_id) DO UPDATE SET settings = excluded.settings, style = excluded.style, \
           state = iif(rendered_settings IS excluded.settings, 'ready', 'pending') \
         WHERE settings <> excluded.settings OR style IS NOT excluded.style",
        [],
    )?;
    Ok(changed)
}

/// Like [`edits`] for the trims of videos.
fn trims(conn: &Connection) -> rusqlite::Result<Vec<Uuid>> {
    let changed = ids(
        conn,
        "SELECT a.id FROM snapshot.assets a JOIN main.assets m ON m.id = a.id \
           LEFT JOIN snapshot.trims s ON s.asset_id = a.id LEFT JOIN main.trims t ON t.asset_id = a.id \
         WHERE (s.start_ms, s.end_ms) IS NOT (t.start_ms, t.end_ms)",
    )?;
    conn.execute(
        "DELETE FROM main.trims WHERE asset_id IN (SELECT id FROM snapshot.assets) \
           AND asset_id NOT IN (SELECT asset_id FROM snapshot.trims)",
        [],
    )?;
    conn.execute(
        "INSERT INTO main.trims (asset_id, start_ms, end_ms, state) \
           SELECT asset_id, start_ms, end_ms, 'pending' FROM snapshot.trims \
           WHERE asset_id IN (SELECT id FROM main.assets) \
         ON CONFLICT (asset_id) DO UPDATE SET start_ms = excluded.start_ms, end_ms = excluded.end_ms, \
           state = iif((rendered_start_ms, rendered_end_ms) IS (excluded.start_ms, excluded.end_ms), \
             'ready', 'pending') \
         WHERE (start_ms, end_ms) IS NOT (excluded.start_ms, excluded.end_ms)",
        [],
    )?;
    Ok(changed)
}

/// The history of the photos and videos the snapshot has, the presets, and the tables of looks both use. The numbers of
/// its edits go on after those of photos that arrived since: they only order the edits of one photo.
fn edit_history(conn: &Connection) -> rusqlite::Result<()> {
    copy(conn, "luts", "1")?;
    copy(conn, "presets", "1")?;
    let last = history(conn, "edit_history")?;
    history(conn, "trim_history")?;
    conn.execute(
        "INSERT INTO main.edit_history_luts (entry_id, sha256) \
         SELECT h.id, l.sha256 FROM snapshot.edit_history_luts l JOIN main.edit_history h ON h.id = l.entry_id + ?1",
        [last],
    )?;
    db::luts::prune(conn)?;
    Ok(())
}

/// Copies the history in `table` and returns the number its ids go on after.
fn history(conn: &Connection, table: &str) -> rusqlite::Result<i64> {
    let last: i64 = conn.query_row(&format!("SELECT ifnull(max(id), 0) FROM main.{table}"), [], |row| row.get(0))?;
    let columns: Vec<String> = columns(conn, table)?.into_iter().filter(|column| column != "\"id\"").collect();
    let columns = columns.join(", ");
    conn.execute(
        &format!(
            "INSERT INTO main.{table} (id, {columns}) \
             SELECT id + ?1, {columns} FROM snapshot.{table} WHERE asset_id IN (SELECT id FROM main.assets)"
        ),
        [last],
    )?;
    Ok(last)
}

/// Keys of the present win: a phone that signed in again since knows its photos by them.
fn albums(conn: &Connection) -> rusqlite::Result<()> {
    copy(
        conn,
        "asset_keys",
        "s.asset_id IN (SELECT id FROM main.assets) AND CASE s.kind \
           WHEN 'device_local' THEN s.scope IN (SELECT id FROM main.devices) \
           WHEN 'immich' THEN s.scope IN (SELECT id FROM main.immich_sources) ELSE 1 END",
    )?;
    conn.execute_batch(
        "DELETE FROM main.album_links WHERE id IN (SELECT id FROM back_links); \
         DELETE FROM main.album_members WHERE (album_id, user_id) IN (SELECT album_id, user_id FROM back_shares); \
         DELETE FROM main.immich_album_assets; DELETE FROM main.immich_albums; \
         UPDATE main.import_albums SET album_id = NULL, created = 0 WHERE album_id IN (SELECT id FROM main.albums) \
           AND album_id NOT IN (SELECT id FROM snapshot.albums); \
         DELETE FROM main.album_assets WHERE album_id NOT IN (SELECT id FROM snapshot.albums); \
         DELETE FROM main.albums WHERE id NOT IN (SELECT id FROM snapshot.albums); \
         CREATE TEMP TABLE back_downloads AS SELECT id, allow_downloads FROM main.albums;",
    )?;
    copy_over(conn, "albums", "1")?;
    copy(
        conn,
        "album_assets",
        "s.asset_id IN (SELECT id FROM main.assets) \
           AND s.added_by = (SELECT user_id FROM snapshot.albums WHERE id = s.album_id)",
    )?;
    conn.execute_batch(
        "UPDATE main.albums SET allow_downloads = \
           coalesce((SELECT d.allow_downloads FROM back_downloads d WHERE d.id = albums.id), 0); \
         DROP TABLE temp.back_downloads; \
         UPDATE main.albums SET cover_id = NULL WHERE cover_id NOT IN (SELECT id FROM main.assets); \
         DELETE FROM main.album_assets AS e WHERE asset_id IN (SELECT id FROM back_since) AND NOT EXISTS ( \
           SELECT 1 FROM main.assets a JOIN main.library_members m ON m.library_id = a.library_id \
           WHERE a.id = e.asset_id AND m.user_id = e.added_by); \
         DELETE FROM main.album_assets AS e WHERE NOT EXISTS ( \
             SELECT 1 FROM main.albums al WHERE al.id = e.album_id AND al.user_id = e.added_by) \
           AND NOT EXISTS (SELECT 1 FROM main.album_members p WHERE p.album_id = e.album_id AND p.user_id = e.added_by);",
    )
}

/// What the imports took from Immich and elsewhere. What came from Immich of assets that are lost is forgotten, so it is
/// taken again. An import that goes on afterwards makes the albums anew that it lost.
fn imports(conn: &Connection) -> rusqlite::Result<()> {
    let source = "s.source_id IN (SELECT id FROM main.immich_sources)";
    copy(conn, "immich_assets", source)?;
    conn.execute(
        "DELETE FROM main.immich_assets WHERE (source_id, immich_id) IN (SELECT scope, key FROM snapshot.asset_keys \
           WHERE kind = 'immich' AND asset_id IN (SELECT id FROM back_gone))",
        [],
    )?;
    copy(conn, "immich_applied", &format!("{source} AND s.asset_id IN (SELECT id FROM main.assets)"))?;
    copy(conn, "immich_albums", source)?;
    copy(conn, "immich_album_assets", source)?;
    let asset = "s.asset_id IN (SELECT id FROM main.assets)";
    copy(conn, "imported_albums", "s.album_id IN (SELECT id FROM main.albums)")?;
    copy(conn, "imported_album_assets", asset)?;
    copy(conn, "imported_fields", asset)
}

/// Faces of assets that arrived since are looked for again: the people they were given to may not exist any more. What
/// is not a face stays that, but there is no command left to undo it.
fn people(conn: &Connection) -> rusqlite::Result<()> {
    let asset = "s.asset_id IN (SELECT id FROM main.assets)";
    let face = "s.face_id IN (SELECT id FROM main.faces)";
    copy(conn, "people", "1")?;
    copy(conn, "person_successors", "1")?;
    copy(conn, "faces", asset)?;
    copy(conn, "dismissed_faces", asset)?;
    conn.execute_batch(
        "DELETE FROM main.dismissed_faces WHERE model = ''; UPDATE main.dismissed_faces SET edit_id = NULL",
    )?;
    copy(conn, "face_scans", asset)?;
    copy(conn, "face_rejections", face)?;
    copy(conn, "face_former_people", face)?;
    copy(conn, "people_apart", "1")?;
    copy(conn, "people_alike", "1")
}

/// Stacks, duplicates, notices about the trash and how to undo corrections.
fn said_about_photos(conn: &Connection) -> rusqlite::Result<()> {
    let asset = "s.asset_id IN (SELECT id FROM main.assets)";
    copy(conn, "stacks", "s.key_asset_id IN (SELECT id FROM main.assets)")?;
    conn.execute(
        "UPDATE main.assets SET stack_id = NULL WHERE stack_id IS NOT NULL \
         AND stack_id NOT IN (SELECT id FROM main.stacks)",
        [],
    )?;
    copy(conn, "duplicate_groups", "1")?;
    copy(conn, "duplicate_members", asset)?;
    copy(conn, "duplicate_checks", asset)?;
    conn.execute_batch(
        "CREATE TEMP TABLE back_single AS SELECT id FROM main.duplicate_groups \
           WHERE (SELECT count(*) FROM main.duplicate_members m WHERE m.group_id = duplicate_groups.id) < 2 \
             AND id IN (SELECT m.group_id FROM snapshot.duplicate_members m WHERE m.asset_id IN (SELECT id FROM back_gone)); \
         DELETE FROM main.duplicate_members WHERE group_id IN (SELECT id FROM back_single); \
         DELETE FROM main.duplicate_groups WHERE id IN (SELECT id FROM back_single); \
         DROP TABLE temp.back_single;",
    )?;
    copy(conn, "trash_notices", "1")?;
    copy(conn, "trash_notice_assets", "s.asset_id IS NULL OR s.asset_id IN (SELECT id FROM main.assets)")?;
    let undoable = format!("{asset} AND s.command_id IN (SELECT id FROM main.commands)");
    copy(conn, "replaced_corrections", &undoable)
}

/// A mark of the present, with the file it hides.
struct HiddenFile {
    user: String,
    command: String,
    hidden_at: i64,
    file: String,
}

/// The files behind what users hide now, whose assets may give way to others with the same ones.
fn hidden_files(conn: &Connection) -> rusqlite::Result<Vec<HiddenFile>> {
    conn.prepare(
        "SELECT h.user_id, h.command_id, h.hidden_at, p.blob_sha256 FROM main.hidden_assets h \
           JOIN main.assets a ON a.id = h.asset_id JOIN main.resources p ON p.id = a.primary_resource_id",
    )?
    .query_map([], |row| {
        Ok(HiddenFile { user: row.get(0)?, command: row.get(1)?, hidden_at: row.get(2)?, file: row.get(3)? })
    })?
    .collect()
}

/// Hides what was hidden in the snapshot, beside what is hidden now, and what goes with any of it.
fn hide(conn: &Connection, now: &[HiddenFile]) -> rusqlite::Result<()> {
    copy(conn, "hidden_assets", "s.asset_id IN (SELECT id FROM main.assets)")?;
    let mut statement = conn.prepare(
        "INSERT INTO main.hidden_assets (user_id, asset_id, command_id, hidden_at, seq) \
           SELECT DISTINCT ?1, r.asset_id, ?2, ?3, 0 FROM main.resources r JOIN main.assets a ON a.id = r.asset_id \
             JOIN main.library_members m ON m.library_id = a.library_id AND m.user_id = ?1 \
           WHERE r.blob_sha256 = ?4 ON CONFLICT DO NOTHING",
    )?;
    for HiddenFile { user, command, hidden_at, file } in now {
        statement.execute(params![user, command, hidden_at, file])?;
    }
    for user in ids(conn, "SELECT DISTINCT user_id FROM main.hidden_assets")? {
        db::hidden::settle_user(conn, user)?;
    }
    Ok(())
}

/// Lets what is lost come back from where it once came: its records as deleted for good go, and the devices that sent
/// it have to sign in again, since they count it as sent for as long as they are signed in.
fn sent_again(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let since = "sha256 IN (SELECT sha256 FROM snapshot.blobs) AND NOT EXISTS (SELECT 1 FROM snapshot.deleted_files s \
                 WHERE s.user_id = d.user_id AND s.sha256 = d.sha256)";
    conn.execute(
        &format!(
            "UPDATE main.users SET deleted_files_forgotten_at = ?1 \
             WHERE id IN (SELECT d.user_id FROM main.deleted_files d WHERE {since})"
        ),
        [now],
    )?;
    conn.execute(&format!("DELETE FROM main.deleted_files AS d WHERE {since}"), [])?;
    conn.execute("UPDATE main.devices SET revoked_at = ?1 WHERE id IN (SELECT id FROM back_devices)", [now])?;
    Ok(())
}

/// The bursts that photos which arrived since belong to or lost photos belonged to.
fn bursts(conn: &Connection) -> rusqlite::Result<BTreeSet<(Uuid, String)>> {
    let mut statement = conn.prepare(
        "SELECT a.library_id, a.burst_id FROM main.assets a JOIN back_since n ON n.id = a.id WHERE a.burst_id IS NOT NULL \
         UNION SELECT s.library_id, s.burst_id FROM snapshot.assets s JOIN back_gone g ON g.id = s.id \
           WHERE s.burst_id IS NOT NULL",
    )?;
    statement.query_map([], |row| Ok((db::uuid(row, 0)?, row.get(1)?)))?.collect()
}

fn since_albums(conn: &Connection, name: &str, now: i64) -> Result<(), RestoreError> {
    let mut statement = conn.prepare(
        "SELECT n.holder, n.id FROM back_since n JOIN main.assets a ON a.id = n.id \
         WHERE a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL ORDER BY n.holder, n.id",
    )?;
    let since: Vec<(Uuid, Uuid)> =
        statement.query_map([], |row| Ok((db::uuid(row, 0)?, db::uuid(row, 1)?)))?.collect::<Result<_, _>>()?;
    for of_one in since.chunk_by(|a, b| a.0 == b.0) {
        let album = Uuid::now_v7();
        let assets: Vec<Uuid> = of_one.iter().map(|(_, asset)| *asset).collect();
        db::albums::create(conn, of_one[0].0, album, name, now).map_err(internal)?;
        db::albums::add(conn, of_one[0].0, None, album, &assets, now)?;
    }
    Ok(())
}

/// Files nothing refers to any more go the usual way, a day after this; files that are in use again stay.
fn files(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    for asset in ids(conn, "SELECT id FROM back_dropped")? {
        db::removals::queue(conn, Removal::Derived(asset), now)?;
    }
    conn.execute_batch(
        "DROP TABLE temp.back_dropped; \
         DELETE FROM main.file_removals WHERE (kind = 'original' AND key IN (SELECT sha256 FROM main.blobs)) \
           OR (kind = 'derived' AND key IN (SELECT id FROM main.assets));",
    )
}

/// Attaches the snapshot at `path` to `conn` for as long as `f` runs.
pub(super) fn beside<T>(
    conn: &mut Connection,
    path: &Path,
    f: impl FnOnce(&mut Connection) -> Result<T, RestoreError>,
) -> Result<T, RestoreError> {
    let path = path.to_str().ok_or_else(|| RestoreError::Unreadable("its path is not UTF-8".to_owned()))?;
    conn.execute(&format!("ATTACH DATABASE ?1 AS {ATTACHED}"), [path])?;
    let result = f(conn);
    conn.execute_batch(&format!("DETACH DATABASE {ATTACHED}"))?;
    result
}

#[cfg(test)]
mod tests;
