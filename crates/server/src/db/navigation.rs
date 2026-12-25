use std::collections::HashSet;

use elea_protocol::{NavigationEntry, NavigationSettings};
use rusqlite::Connection;
use uuid::Uuid;

/// Every entry in the order the navigation has them, with its name in `navigation_hidden`.
const ENTRIES: [(NavigationEntry, &str); 9] = [
    (NavigationEntry::Albums, "albums"),
    (NavigationEntry::Collections, "collections"),
    (NavigationEntry::People, "people"),
    (NavigationEntry::Places, "places"),
    (NavigationEntry::Favourites, "favourites"),
    (NavigationEntry::Archive, "archive"),
    (NavigationEntry::Duplicates, "duplicates"),
    (NavigationEntry::GuestPhotos, "guest_photos"),
    (NavigationEntry::Trash, "trash"),
];

/// What `user` hid from the navigation; nothing until they do.
pub fn settings(conn: &Connection, user: Uuid) -> rusqlite::Result<NavigationSettings> {
    let hidden = conn
        .prepare("SELECT entry FROM navigation_hidden WHERE user_id = ?1")?
        .query_map([user.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<HashSet<String>>>()?;
    let hidden = ENTRIES.iter().filter(|(_, name)| hidden.contains(*name)).map(|(entry, _)| *entry).collect();
    Ok(NavigationSettings { hidden })
}

/// Hides exactly the entries `settings` names from the navigation of `user`.
pub fn set_settings(conn: &Connection, user: Uuid, settings: &NavigationSettings) -> rusqlite::Result<()> {
    let user = user.to_string();
    conn.execute("DELETE FROM navigation_hidden WHERE user_id = ?1", [&user])?;
    let mut hide = conn.prepare("INSERT INTO navigation_hidden (user_id, entry) VALUES (?1, ?2)")?;
    for (entry, name) in ENTRIES {
        if settings.hidden.contains(&entry) {
            hide.execute((&user, name))?;
        }
    }
    Ok(())
}
