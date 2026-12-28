//! The `.xmp` files beside photos, and what an asset gets from them: what somebody said by hand stands above the newest
//! of them, and that above what the photo says itself.

use std::collections::BTreeSet;

use elea_media::Labels;
use elea_protocol::Keyword;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets;
use super::imported::{self, Field};

/// What an `.xmp` file says, ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// When it was written, in Unix seconds.
    pub written_at: i64,
    /// 0 when it says that there are no stars.
    pub rating: Option<u8>,
    pub keywords: Vec<Keyword>,
    pub caption: Option<String>,
}

/// What became other than it was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct News {
    pub labels: bool,
    pub caption: bool,
}

pub(super) fn insert(conn: &Connection, resource: Uuid, said: &Said) -> rusqlite::Result<()> {
    let names: Vec<&str> = said.keywords.iter().map(|keyword| keyword.name.as_str()).collect();
    let names = serde_json::to_string(&names).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    conn.execute(
        "INSERT INTO sidecars (resource_id, written_at, rating, keywords, caption) VALUES (?1, ?2, ?3, ?4, ?5)",
        (resource.to_string(), said.written_at, said.rating, names, &said.caption),
    )?;
    Ok(())
}

/// Gives the `copy` of a file what its sidecar says.
pub(super) fn copy(conn: &Connection, resource: &str, copy: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sidecars (resource_id, written_at, rating, keywords, caption) \
         SELECT ?2, written_at, rating, keywords, caption FROM sidecars WHERE resource_id = ?1",
        (resource, copy),
    )?;
    Ok(())
}

/// Brings the stars, the keywords and the caption of the asset in line with its files. Does nothing without a sidecar.
pub fn settle(conn: &Connection, asset: Uuid) -> rusqlite::Result<News> {
    let sidecars = of(conn, asset)?;
    let Some(newest) = sidecars.first() else {
        return Ok(News::default());
    };
    let files = files(conn, asset)?;
    let rated = settle_rating(conn, asset, &sidecars, newest, &files)?;
    let sorted = settle_keywords(conn, asset, newest, &files)?;
    if rated || sorted {
        assets::touch(conn, asset)?;
    }
    Ok(News { labels: rated || sorted, caption: settle_caption(conn, asset, newest)? })
}

/// What the sidecars of the asset say, the newest first; of those written at once the one that came last.
fn of(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<Said>> {
    let mut statement = conn.prepare(
        "SELECT s.written_at, s.rating, s.keywords, s.caption FROM resources r JOIN sidecars s ON s.resource_id = r.id \
         WHERE r.asset_id = ?1 ORDER BY s.written_at DESC, r.id DESC",
    )?;
    statement
        .query_map([asset.to_string()], |row| {
            let names: Vec<String> = serde_json::from_str(&row.get::<_, String>(2)?)
                .map_err(|error| rusqlite::Error::FromSqlConversionFailure(2, Type::Text, error.into()))?;
            Ok(Said {
                written_at: row.get(0)?,
                rating: row.get(1)?,
                keywords: names.iter().filter_map(|name| Keyword::new(name)).collect(),
                caption: row.get(3)?,
            })
        })?
        .collect()
}

/// What the photos and videos of the asset say themselves, the first to arrive first.
fn files(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<Labels>> {
    let mut statement =
        conn.prepare("SELECT metadata FROM resources WHERE asset_id = ?1 AND metadata IS NOT NULL ORDER BY id")?;
    statement
        .query_map([asset.to_string()], |row| {
            let metadata = serde_json::from_str(&row.get::<_, String>(0)?)
                .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))?;
            Ok(Labels::of(&metadata))
        })?
        .collect()
}

fn settle_rating(
    conn: &Connection,
    asset: Uuid,
    sidecars: &[Said],
    newest: &Said,
    files: &[Labels],
) -> rusqlite::Result<bool> {
    let now: Option<(u8, bool)> = conn
        .query_row("SELECT rating, chosen FROM asset_ratings WHERE asset_id = ?1", [asset.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let its_own = |stars: u8| {
        files.iter().any(|file| file.rating == Some(stars)) || sidecars.iter().any(|said| said.rating == Some(stars))
    };
    // Stars that no file of the asset has are those of a duplicate merged into it.
    if now.is_some_and(|(stars, chosen)| chosen || !its_own(stars)) {
        return Ok(false);
    }
    let stars = newest.rating.or_else(|| files.iter().find_map(|file| file.rating)).filter(|&stars| stars > 0);
    if stars == now.map(|(stars, _)| stars) {
        return Ok(false);
    }
    match stars {
        Some(stars) => conn.execute(
            "INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES (?1, ?2, 0) \
             ON CONFLICT DO UPDATE SET rating = excluded.rating",
            (asset.to_string(), stars),
        )?,
        None => conn.execute("DELETE FROM asset_ratings WHERE asset_id = ?1", [asset.to_string()])?,
    };
    Ok(true)
}

fn settle_keywords(conn: &Connection, asset: Uuid, newest: &Said, files: &[Labels]) -> rusqlite::Result<bool> {
    let id = asset.to_string();
    let said = || newest.keywords.iter().chain(files.iter().flat_map(|file| &file.keywords));
    let keys: BTreeSet<&str> = said().map(|keyword| keyword.key.as_str()).collect();
    let keys = serde_json::to_string(&keys).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let mut changed = conn.execute(
        "DELETE FROM asset_keywords WHERE asset_id = ?1 AND chosen = 0 AND belongs = 1 \
         AND key NOT IN (SELECT value FROM json_each(?2))",
        (&id, keys),
    )?;
    let mut insert = conn.prepare(
        "INSERT INTO asset_keywords (asset_id, key, name, belongs, chosen) VALUES (?1, ?2, ?3, 1, 0) \
         ON CONFLICT DO NOTHING",
    )?;
    for Keyword { key, name } in said() {
        changed += insert.execute((&id, key, name))?;
    }
    Ok(changed > 0)
}

fn settle_caption(conn: &Connection, asset: Uuid, newest: &Said) -> rusqlite::Result<bool> {
    let (now, chosen): (Option<String>, Option<bool>) = conn.query_row(
        "SELECT a.caption, o.chosen FROM assets a LEFT JOIN caption_origins o ON o.asset_id = a.id WHERE a.id = ?1",
        [asset.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let is_open = match chosen {
        Some(chosen) => !chosen,
        None => now.is_none() && !imported::filled(conn, asset)?.contains(&Field::Caption),
    };
    if !is_open || now == newest.caption {
        return Ok(false);
    }
    assets::take_caption(conn, asset, newest.caption.as_deref())?;
    Ok(true)
}
