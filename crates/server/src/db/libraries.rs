use std::collections::{BTreeSet, HashMap};

use elea_protocol::{LeaveKeep, Library, LibraryKind, LibraryMember, SharedLibraryInvitation};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::{next_seq, time, uuid};
use crate::error::Error;

/// The libraries `user` is a member of, personal first, with their members.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Library>> {
    let mut statement = conn.prepare(
        "SELECT l.id, l.kind, l.name FROM libraries l JOIN library_members m ON m.library_id = l.id \
         WHERE m.user_id = ?1 ORDER BY l.kind = 'shared', l.id",
    )?;
    let mut libraries = statement
        .query_map([user.to_string()], |row| {
            let kind = if row.get::<_, String>(1)? == "shared" { LibraryKind::Shared } else { LibraryKind::Personal };
            Ok(Library { id: uuid(row, 0)?, kind, name: row.get(2)?, members: Vec::new() })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut members = conn.prepare(
        "SELECT m.library_id, u.id, u.name FROM library_members m JOIN users u ON u.id = m.user_id \
         WHERE m.library_id IN (SELECT library_id FROM library_members WHERE user_id = ?1) \
         ORDER BY m.created_at, m.seq",
    )?;
    let mut by_library: HashMap<Uuid, Vec<LibraryMember>> = HashMap::new();
    for row in members.query_map([user.to_string()], |row| {
        Ok((uuid(row, 0)?, LibraryMember { id: uuid(row, 1)?, name: row.get(2)? }))
    })? {
        let (library, member) = row?;
        by_library.entry(library).or_default().push(member);
    }
    for library in &mut libraries {
        library.members = by_library.remove(&library.id).unwrap_or_default();
    }
    Ok(libraries)
}

/// The personal library of `user`.
pub fn personal(conn: &Connection, user: Uuid) -> rusqlite::Result<Uuid> {
    conn.query_row("SELECT id FROM libraries WHERE kind = 'personal' AND owner_id = ?1", [user.to_string()], |row| {
        uuid(row, 0)
    })
}

/// The shared library, if one exists.
pub fn shared(conn: &Connection) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row("SELECT id FROM libraries WHERE kind = 'shared'", [], |row| uuid(row, 0)).optional()
}

/// The shared library, when `user` is a member: `shared_library_not_found` without one, `not_a_member` otherwise.
pub fn shared_of_member(conn: &Connection, user: Uuid) -> Result<Uuid, Error> {
    let library = shared(conn)?.ok_or_else(|| Error::not_found("shared_library_not_found"))?;
    if is_member(conn, library, user)? {
        Ok(library)
    } else {
        Err(Error::client(axum::http::StatusCode::FORBIDDEN, "not_a_member", "only members may do this"))
    }
}

pub fn is_member(conn: &Connection, library: Uuid, user: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM library_members WHERE library_id = ?1 AND user_id = ?2)",
        (library.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// Creates the shared library with `user` as its first member.
pub fn create_shared(conn: &Connection, user: Uuid, name: &str, now: i64) -> Result<Uuid, Error> {
    if shared(conn)?.is_some() {
        return Err(Error::conflict("shared_library_exists", "the server has a shared library already"));
    }
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO libraries (id, kind, name, created_at, seq) VALUES (?1, 'shared', ?2, ?3, ?4)",
        (id.to_string(), name, now, next_seq(conn)?),
    )?;
    add_member(conn, id, user, now)?;
    Ok(id)
}

pub fn add_member(conn: &Connection, library: Uuid, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO library_members (library_id, user_id, created_at, seq) VALUES (?1, ?2, ?3, ?4)",
        (library.to_string(), user.to_string(), now, next_seq(conn)?),
    )?;
    touch(conn, library)
}

pub fn rename(conn: &Connection, library: Uuid, name: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE libraries SET name = ?1, seq = ?2 WHERE id = ?3",
        (name, next_seq(conn)?, library.to_string()),
    )?;
    Ok(())
}

/// Marks the library as changed, as when its members change.
pub fn touch(conn: &Connection, library: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE libraries SET seq = ?1 WHERE id = ?2", (next_seq(conn)?, library.to_string()))?;
    Ok(())
}

/// `user` leaves the shared library, which keeps other members, with copies in their personal library of its visible
/// assets that are not in the trash: all of them, or those they contributed, and of the people they show. Their own
/// keys and album entries follow the copies; the rest of their keys and album entries on the library's assets, their contribution rules and their
/// notices about the library are removed. Returns the copies.
pub fn leave(conn: &Connection, library: Uuid, user: Uuid, keep: LeaveKeep, now: i64) -> rusqlite::Result<Vec<Uuid>> {
    let personal = personal(conn, user)?;
    let mut statement = conn.prepare(
        "SELECT id, burst_id FROM assets WHERE library_id = ?1 AND primary_resource_id IS NOT NULL \
         AND trashed_at IS NULL AND (?3 OR contributor_id = ?2) ORDER BY id",
    )?;
    let originals: Vec<(Uuid, Option<String>)> = statement
        .query_map((library.to_string(), user.to_string(), keep == LeaveKeep::Everything), |row| {
            Ok((uuid(row, 0)?, row.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut copies = Vec::with_capacity(originals.len());
    let mut pairs = Vec::with_capacity(originals.len());
    let mut bursts = BTreeSet::new();
    for (original, burst) in originals {
        let copy = super::assets::copy(conn, original, personal, user, now)?;
        conn.execute(
            &format!("UPDATE asset_keys SET asset_id = ?3 WHERE asset_id = ?1 AND {}", super::keys::OWN),
            (original.to_string(), user.to_string(), copy.to_string()),
        )?;
        conn.execute(
            "UPDATE album_assets SET asset_id = ?3, seq = ?4 \
             WHERE asset_id = ?1 AND album_id IN (SELECT id FROM albums WHERE user_id = ?2)",
            (original.to_string(), user.to_string(), copy.to_string(), next_seq(conn)?),
        )?;
        copies.push(copy);
        pairs.push((original, copy));
        bursts.extend(burst);
    }
    for burst in bursts {
        super::stacks::restack_burst(conn, personal, &burst, now)?;
    }
    super::people::copy_into(conn, &pairs, personal, now)?;
    conn.execute(
        &format!(
            "DELETE FROM asset_keys WHERE asset_id IN (SELECT id FROM assets WHERE library_id = ?1) AND {}",
            super::keys::OWN
        ),
        (library.to_string(), user.to_string()),
    )?;
    conn.execute(
        "DELETE FROM album_assets WHERE album_id IN (SELECT id FROM albums WHERE user_id = ?2) \
         AND asset_id IN (SELECT id FROM assets WHERE library_id = ?1)",
        (library.to_string(), user.to_string()),
    )?;
    conn.execute("DELETE FROM contribution_rules WHERE user_id = ?1", [user.to_string()])?;
    super::notices::forget_member(conn, library, user)?;
    remove_member(conn, library, user, now)?;
    touch(conn, library)?;
    Ok(copies)
}

/// The last member, `user`, leaves the shared library: its assets move into their personal library, then the library,
/// its invitations, which their invitees hear of, its notices and every contribution rule are deleted.
pub fn dissolve(conn: &Connection, library: Uuid, user: Uuid, now: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("SELECT id FROM assets WHERE library_id = ?1")?;
    let assets: Vec<Uuid> =
        statement.query_map([library.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    let personal = personal(conn, user)?;
    // Before the assets: a face whose people are in the library it moves into keeps its person.
    super::people::move_library(conn, library, personal)?;
    super::assets::move_into(conn, &assets, personal, now)?;
    conn.execute(
        "UPDATE users SET invitations_seq = ?1 \
         WHERE id IN (SELECT user_id FROM library_invitations WHERE library_id = ?2)",
        (next_seq(conn)?, library.to_string()),
    )?;
    conn.execute("DELETE FROM library_invitations WHERE library_id = ?1", [library.to_string()])?;
    conn.execute("DELETE FROM contribution_rules", [])?;
    remove_member(conn, library, user, now)?;
    super::duplicates::forget_library(conn, library)?;
    super::notices::forget_library(conn, library)?;
    conn.execute("DELETE FROM libraries WHERE id = ?1", [library.to_string()])?;
    Ok(())
}

pub fn member_count(conn: &Connection, library: Uuid) -> rusqlite::Result<i64> {
    conn.query_row("SELECT count(*) FROM library_members WHERE library_id = ?1", [library.to_string()], |row| {
        row.get(0)
    })
}

fn remove_member(conn: &Connection, library: Uuid, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM library_members WHERE library_id = ?1 AND user_id = ?2",
        (library.to_string(), user.to_string()),
    )?;
    conn.execute(
        "INSERT INTO member_departures (library_id, user_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)",
        (library.to_string(), user.to_string(), next_seq(conn)?, now),
    )?;
    Ok(())
}

/// The library as `user` sees it.
pub fn get(conn: &Connection, user: Uuid, library: Uuid) -> Result<Library, Error> {
    list(conn, user)?
        .into_iter()
        .find(|found| found.id == library)
        .ok_or_else(|| Error::internal("the library vanished"))
}

/// Invites `user` into `library`. Fails for unknown and disabled users, members and users invited already.
pub fn invite(conn: &Connection, library: Uuid, user: Uuid, invited_by: Uuid, now: i64) -> Result<Uuid, Error> {
    let enabled: Option<bool> = conn
        .query_row("SELECT disabled_at IS NULL FROM users WHERE id = ?1", [user.to_string()], |row| row.get(0))
        .optional()?;
    if enabled != Some(true) {
        return Err(Error::not_found("user_not_found"));
    }
    if is_member(conn, library, user)? {
        return Err(Error::conflict("already_member", "the user is a member already"));
    }
    let id = Uuid::now_v7();
    let added = conn.execute(
        "INSERT INTO library_invitations (id, library_id, user_id, invited_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT DO NOTHING",
        (id.to_string(), library.to_string(), user.to_string(), invited_by.to_string(), now),
    )?;
    if added == 0 {
        return Err(Error::conflict("already_invited", "the user has a pending invitation"));
    }
    invitations_changed(conn, library, user)?;
    Ok(id)
}

/// Marks the invitations of `library` and those `user` received as changed, so the members and the invitee hear of it.
fn invitations_changed(conn: &Connection, library: Uuid, user: Uuid) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    conn.execute("UPDATE libraries SET invitations_seq = ?1 WHERE id = ?2", (seq, library.to_string()))?;
    conn.execute("UPDATE users SET invitations_seq = ?1 WHERE id = ?2", (seq, user.to_string()))?;
    Ok(())
}

const INVITATION: &str = "SELECT i.id, u.id, u.name, b.id, b.name, i.created_at FROM library_invitations i \
                          JOIN users u ON u.id = i.user_id JOIN users b ON b.id = i.invited_by";

fn invitation(row: &rusqlite::Row<'_>) -> rusqlite::Result<SharedLibraryInvitation> {
    Ok(SharedLibraryInvitation {
        id: uuid(row, 0)?,
        user: LibraryMember { id: uuid(row, 1)?, name: row.get(2)? },
        invited_by: LibraryMember { id: uuid(row, 3)?, name: row.get(4)? },
        created_at: time(row, 5)?,
    })
}

/// Pending invitations `user` received, and as a member of the library every one pending for it; oldest first.
pub fn invitations(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<SharedLibraryInvitation>> {
    let mut statement = conn.prepare(&format!(
        "{INVITATION} WHERE i.user_id = ?1 OR EXISTS (SELECT 1 FROM library_members m \
           WHERE m.library_id = i.library_id AND m.user_id = ?1) ORDER BY i.id"
    ))?;
    statement.query_map([user.to_string()], invitation)?.collect()
}

pub fn invitation_of(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<SharedLibraryInvitation>> {
    conn.query_row(&format!("{INVITATION} WHERE i.id = ?1"), [id.to_string()], invitation).optional()
}

/// Removes an invitation addressed to `user` and returns its library; `library_invitation_not_found` when there is none.
pub fn take_invitation(conn: &Connection, id: Uuid, user: Uuid) -> Result<Uuid, Error> {
    let library = conn
        .query_row(
            "DELETE FROM library_invitations WHERE id = ?1 AND user_id = ?2 RETURNING library_id",
            (id.to_string(), user.to_string()),
            |row| uuid(row, 0),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("library_invitation_not_found"))?;
    invitations_changed(conn, library, user)?;
    Ok(library)
}
