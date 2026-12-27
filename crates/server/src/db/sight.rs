//! What a user sees: the assets of the libraries they belong to, without those they hid from themselves. A statement
//! that shows an asset to somebody, counts it or tells anything of it takes the condition from here, and only the code
//! that changes memberships names them itself. The other way to an asset, a shared album, is decided in
//! [`super::album_access`], which asks here what the one who added it sees.
//!
//! [`in_library_of!`] is for the rest: what belongs to a library as a person or a tombstone does, and whether the server
//! holds a file for somebody already.

use elea_protocol::TimelineScope;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;

/// Whether `$user` hid the asset with the id `$id`.
macro_rules! hidden_by {
    ($id:expr, $user:expr) => {
        concat!("EXISTS (SELECT 1 FROM hidden_assets h WHERE h.user_id = ", $user, " AND h.asset_id = ", $id, ")")
    };
}
pub(super) use hidden_by;

/// Joins to a statement's asset `$asset` the membership `m` through which `$user` sees it, and so leaves out what they do
/// not see.
macro_rules! join_seen_by {
    ($asset:literal, $user:literal) => {
        concat!(
            "JOIN library_members m ON m.library_id = ",
            $asset,
            ".library_id AND m.user_id = ",
            $user,
            " AND NOT ",
            $crate::db::sight::hidden_by!(concat!($asset, ".id"), $user)
        )
    };
}
pub(super) use join_seen_by;

/// Whether `$user` sees asset `$asset`.
macro_rules! seen_by {
    ($asset:literal, $user:literal) => {
        concat!(
            "(EXISTS (SELECT 1 FROM library_members m WHERE m.library_id = ",
            $asset,
            ".library_id AND m.user_id = ",
            $user,
            ") AND NOT ",
            $crate::db::sight::hidden_by!(concat!($asset, ".id"), $user),
            ")"
        )
    };
}
pub(super) use seen_by;

/// Whether `$user` is enabled and sees asset `$asset`, for a statement about many assets of an album: the memberships of
/// all users are few and read once, not for every asset.
macro_rules! seen_by_enabled {
    ($asset:literal, $user:literal) => {
        concat!(
            "((",
            $user,
            ", ",
            $asset,
            ".library_id) IN (SELECT v.id, m.library_id FROM users v \
               JOIN library_members m ON m.user_id = v.id WHERE v.disabled_at IS NULL) AND NOT ",
            $crate::db::sight::hidden_by!(concat!($asset, ".id"), $user),
            ")"
        )
    };
}
pub(super) use seen_by_enabled;

/// Joins the membership `m` of `$user` in the library with the id `$library`. It does not say that they see an asset.
macro_rules! in_library_of {
    ($library:literal, $user:literal) => {
        concat!("JOIN library_members m ON m.library_id = ", $library, " AND m.user_id = ", $user)
    };
}
pub(super) use in_library_of;

/// The libraries `user` belongs to, and since which change. For statements that go through one library after the other
/// in the order of an index.
pub(super) fn memberships(conn: &Connection, user: &str) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut statement = conn.prepare("SELECT library_id, seq FROM library_members WHERE user_id = ?1")?;
    statement.query_map([user], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
}

/// The libraries of a user in a scope, with whose eyes they are looked at; `None` where the scope leaves one out or the
/// user has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Libraries {
    viewer: Uuid,
    personal: Option<Uuid>,
    shared: Option<Uuid>,
}

impl Libraries {
    pub fn of(conn: &Connection, user: Uuid, scope: TimelineScope) -> rusqlite::Result<Self> {
        let personal = super::libraries::personal(conn, user)?;
        let shared = conn
            .query_row(
                concat!("SELECT l.id FROM libraries l ", in_library_of!("l.id", "?1"), " WHERE l.kind = 'shared'"),
                [user.to_string()],
                |row| uuid(row, 0),
            )
            .optional()?;
        Ok(match scope {
            TimelineScope::All => Self { viewer: user, personal: Some(personal), shared },
            TimelineScope::Personal => Self { viewer: user, personal: Some(personal), shared: None },
            TimelineScope::Shared => Self { viewer: user, personal: None, shared },
        })
    }

    pub fn ids(self) -> Vec<Uuid> {
        self.personal.into_iter().chain(self.shared).collect()
    }

    /// `:viewer` of [`seen_in`].
    pub(super) fn viewer(self) -> String {
        self.viewer.to_string()
    }

    /// `:personal` of [`seen_in`].
    pub(super) fn personal(self) -> Option<String> {
        self.personal.map(|id| id.to_string())
    }

    /// `:shared` of [`seen_in`].
    pub(super) fn shared(self) -> Option<String> {
        self.shared.map(|id| id.to_string())
    }
}

/// Whether the user of some [`Libraries`] sees asset `x` in them. Takes `:personal`, `:shared` and `:viewer`. Give an
/// asset that is looked up from another row as `+x`: a column behind a plus chooses no index, or SQLite would go
/// through the whole libraries instead.
pub(super) fn seen_in(x: &str) -> String {
    // A statement run without `:viewer` has NULL there, and shows nothing rather than everything.
    format!("{x}.library_id IN (:personal, :shared) AND :viewer IS NOT NULL AND {}", not_hidden(x))
}

/// Whether the user of some [`Libraries`] does not hide asset `x`. Takes `:viewer`. It says nothing of the library, as
/// is right only where that is asked for beside it.
pub(super) fn not_hidden(x: &str) -> String {
    format!("{x}.id NOT IN (SELECT asset_id FROM hidden_assets WHERE user_id = :viewer)")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// What reads the memberships for their own sake: to change, list or restore them.
    const KEEPERS: [&str; 4] = ["db/libraries.rs", "db/sight.rs", "db/users.rs", "restore/back.rs"];

    fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn no_statement_decides_by_itself_what_a_user_sees() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&root, &mut files);
        let mut naming = Vec::new();
        for file in files {
            let name = file.strip_prefix(&root).expect("below the root").to_string_lossy().replace('\\', "/");
            let text = fs::read_to_string(&file).expect("a source file");
            let (code, _) = text.split_once("mod tests {").unwrap_or((&text, ""));
            if !name.ends_with("tests.rs") && code.contains("library_members") {
                naming.push(name);
            }
        }
        naming.sort();
        assert_eq!(naming, KEEPERS, "take the condition from `db::sight`");
    }
}
