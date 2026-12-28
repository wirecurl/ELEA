//! The stars and keywords of assets: what their files say, until a member of their library says otherwise.

use elea_media::Labels;
use elea_protocol::{AssetLabels, Keyword, KeywordSummary, KeywordsMatch, TimelineScope};
use rusqlite::{Connection, Row, named_params};
use serde::Serialize;
use uuid::Uuid;

use super::assets::touch;
use super::sight::{Libraries, seen_in};
use super::uuid;
use crate::error::Error;

/// The columns of asset `a` that [`rating`] and [`keywords`] read.
macro_rules! label_columns {
    () => {
        "(SELECT nullif(rating, 0) FROM asset_ratings WHERE asset_id = a.id), \
         (SELECT json_group_array(name ORDER BY key) FROM asset_keywords WHERE asset_id = a.id AND belongs = 1)"
    };
}
pub(crate) use label_columns;

/// The stars and the keywords from the columns `label_columns!` starting at `index`.
pub(crate) fn labels(row: &Row<'_>, index: usize) -> rusqlite::Result<(Option<u8>, Vec<String>)> {
    let keywords: String = row.get(index + 1)?;
    let keywords = serde_json::from_str(&keywords).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index + 1, rusqlite::types::Type::Text, error.into())
    })?;
    Ok((row.get(index)?, keywords))
}

/// Which stars and keywords the assets of a list have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wanted {
    pub stars: Option<Stars>,
    /// Their keys, each once.
    pub keywords: Vec<String>,
    pub keywords_match: KeywordsMatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stars {
    AtLeast(u8),
    None,
}

impl Wanted {
    /// The condition on asset `x`, empty when any will do. Takes `:keywords`, which [`Self::keywords`] gives.
    pub(super) fn takes_in(&self, x: &str) -> String {
        let stars = match self.stars {
            Some(Stars::AtLeast(stars)) => format!(" AND {x}.id IN ({})", rated(stars)),
            Some(Stars::None) => format!(" AND {x}.id NOT IN ({})", rated(1)),
            None => String::new(),
        };
        if self.keywords.is_empty() {
            stars
        } else {
            format!("{stars} AND {x}.id IN ({})", having(":keywords", self.keywords_match))
        }
    }

    pub(super) fn keywords(&self) -> rusqlite::Result<Option<String>> {
        if self.keywords.is_empty() { Ok(None) } else { json(&self.keywords).map(Some) }
    }
}

/// The assets with at least `stars`.
pub(super) fn rated(stars: u8) -> String {
    format!("SELECT asset_id FROM asset_ratings WHERE rating >= {stars}")
}

/// The assets with the keywords whose keys the JSON list `keys` holds, each once.
pub(super) fn having(keys: &str, keywords: KeywordsMatch) -> String {
    let any = format!(
        "SELECT k.asset_id FROM json_each({keys}) j JOIN asset_keywords k ON k.key = j.value AND k.belongs = 1"
    );
    match keywords {
        KeywordsMatch::Any => any,
        KeywordsMatch::All => format!("{any} GROUP BY k.asset_id HAVING count(*) = json_array_length({keys})"),
    }
}

fn json(value: &impl Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// Adds what a file of the asset says to what there is, and returns whether that was news. What somebody chose stays.
pub(super) fn add(conn: &Connection, asset: Uuid, labels: &Labels) -> rusqlite::Result<bool> {
    let asset = asset.to_string();
    let mut added = 0;
    if let Some(rating) = labels.rating {
        added += conn.execute(
            "INSERT INTO asset_ratings (asset_id, rating, chosen) SELECT id, ?2, 0 FROM assets WHERE id = ?1 \
             ON CONFLICT DO NOTHING",
            (&asset, rating),
        )?;
    }
    for Keyword { key, name } in &labels.keywords {
        added += conn.execute(
            "INSERT INTO asset_keywords (asset_id, key, name, belongs, chosen) \
             SELECT id, ?2, ?3, 1, 0 FROM assets WHERE id = ?1 \
             ON CONFLICT DO NOTHING",
            (&asset, key, name),
        )?;
    }
    Ok(added > 0)
}

/// The stars and keywords of assets, which `user` sees outside the trash.
pub fn of_assets(conn: &Connection, user: Uuid, assets: &[Uuid]) -> Result<Vec<AssetLabels>, Error> {
    super::assets::check_editable(conn, user, assets)?;
    let mut statement = conn.prepare(concat!("SELECT ", label_columns!(), " FROM assets a WHERE a.id = ?1"))?;
    let labels = assets.iter().map(|&asset| {
        let (rating, keywords) = statement.query_row([asset.to_string()], |row| labels(row, 0))?;
        Ok(AssetLabels { asset_id: asset, rating, keywords })
    });
    labels.collect()
}

/// Gives the assets so many stars, or none, whatever their files say.
pub fn rate(conn: &Connection, assets: &[Uuid], rating: Option<u8>) -> rusqlite::Result<()> {
    for &asset in assets {
        let before = conn.query_row(
            "SELECT (SELECT rating FROM asset_ratings WHERE asset_id = ?1)",
            [asset.to_string()],
            |row| row.get::<_, Option<u8>>(0),
        )?;
        conn.execute(
            "INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES (?1, ?2, 1) \
             ON CONFLICT DO UPDATE SET rating = excluded.rating, chosen = 1",
            (asset.to_string(), rating.unwrap_or(0)),
        )?;
        if before.unwrap_or(0) != rating.unwrap_or(0) {
            touch(conn, asset)?;
        }
    }
    Ok(())
}

/// Gives the assets the keywords of `add` and takes those of `remove` away, whatever their files say. One they have
/// already stays as it is written, and no file takes it away any more.
pub fn change_keywords(
    conn: &Connection,
    assets: &[Uuid],
    add: &[Keyword],
    remove: &[Keyword],
) -> rusqlite::Result<()> {
    let mut insert = conn.prepare(
        "INSERT INTO asset_keywords (asset_id, key, name, belongs, chosen) VALUES (?1, ?2, ?3, 1, 1) \
         ON CONFLICT DO UPDATE SET name = excluded.name, belongs = 1 WHERE belongs = 0",
    )?;
    let mut choose = conn.prepare("UPDATE asset_keywords SET chosen = 1 WHERE asset_id = ?1 AND key = ?2")?;
    let mut hide =
        conn.prepare("UPDATE asset_keywords SET belongs = 0 WHERE asset_id = ?1 AND key = ?2 AND belongs = 1")?;
    for &asset in assets {
        let id = asset.to_string();
        let mut changed = 0;
        for Keyword { key, .. } in remove {
            changed += hide.execute((&id, key))?;
        }
        for Keyword { key, name } in add {
            changed += insert.execute((&id, key, name))?;
            choose.execute((&id, key))?;
        }
        if changed > 0 {
            touch(conn, asset)?;
        }
    }
    Ok(())
}

/// The keywords of the assets the library view shows, the one with the most first.
pub fn keywords(conn: &Connection, user: Uuid, scope: TimelineScope) -> rusqlite::Result<Vec<KeywordSummary>> {
    let libraries = Libraries::of(conn, user, scope)?;
    // Beside a lone `min`, SQLite takes the other columns from the row that has it.
    let mut statement = conn.prepare(&format!(
        "SELECT name, assets FROM (SELECT k.key, k.name, count(*) AS assets, min(k.asset_id) \
           FROM assets a JOIN asset_keywords k ON k.asset_id = a.id AND k.belongs = 1 \
           WHERE {seen} AND a.trashed_at IS NULL AND a.archived = 0 GROUP BY k.key) ORDER BY assets DESC, key",
        seen = seen_in("a"),
    ))?;
    statement
        .query_map(named_params! { ":personal": libraries.personal(), ":shared": libraries.shared(), ":viewer": libraries.viewer() }, |row| {
            Ok(KeywordSummary { name: row.get(0)?, asset_count: row.get(1)? })
        })?
        .collect()
}

/// Gives the `copy` of an asset what the asset has.
pub(super) fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    let ids = (asset.to_string(), copy.to_string());
    for sql in [
        "INSERT INTO asset_ratings (asset_id, rating, chosen) \
           SELECT ?2, rating, chosen FROM asset_ratings WHERE asset_id = ?1",
        "INSERT INTO asset_keywords (asset_id, key, name, belongs, chosen) \
           SELECT ?2, key, name, belongs, chosen FROM asset_keywords WHERE asset_id = ?1",
        "INSERT INTO asset_labels_pending (asset_id) SELECT ?2 FROM asset_labels_pending WHERE asset_id = ?1",
    ] {
        conn.execute(sql, (&ids.0, &ids.1))?;
    }
    Ok(())
}

/// Lets the kept one of several duplicates take over the keywords of the others that nobody took away from it, and the
/// most stars one of them has while it has none and nobody took them away. No file of its own names what it takes over,
/// so none takes that away again.
pub(super) fn take_over(conn: &Connection, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<()> {
    let (id, others) = (kept.to_string(), json(&others)?);
    let mut taken = conn.execute(
        "INSERT INTO asset_ratings (asset_id, rating, chosen) \
         SELECT ?1, rating, chosen FROM asset_ratings WHERE rating > 0 \
           AND asset_id IN (SELECT value FROM json_each(?2)) ORDER BY rating DESC LIMIT 1 \
         ON CONFLICT DO NOTHING",
        (&id, &others),
    )?;
    conn.execute(
        "UPDATE asset_keywords SET chosen = 1 WHERE asset_id = ?1 AND belongs = 1 \
           AND key IN (SELECT key FROM asset_keywords WHERE belongs = 1 AND chosen = 1 \
             AND asset_id IN (SELECT value FROM json_each(?2)))",
        (&id, &others),
    )?;
    taken += conn.execute(
        "INSERT INTO asset_keywords (asset_id, key, name, belongs, chosen) \
         SELECT ?1, key, name, 1, 1 FROM asset_keywords WHERE belongs = 1 \
           AND asset_id IN (SELECT value FROM json_each(?2)) ORDER BY asset_id \
         ON CONFLICT DO NOTHING",
        (&id, &others),
    )?;
    if taken > 0 { touch(conn, kept) } else { Ok(()) }
}

/// An asset whose files nobody asked for stars and keywords yet, with what exiftool said of each of them.
#[derive(Debug, Clone)]
pub struct Pending {
    pub asset: Uuid,
    pub metadata: Vec<String>,
}

/// The next `limit` of them, the newest first.
pub fn pending(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Pending>> {
    let mut files = conn.prepare(
        "SELECT r.metadata FROM resources r JOIN assets a ON a.id = r.asset_id \
         WHERE r.asset_id = ?1 AND r.metadata IS NOT NULL ORDER BY r.id IS NOT a.primary_resource_id, r.id",
    )?;
    let mut assets = conn.prepare("SELECT asset_id FROM asset_labels_pending ORDER BY asset_id DESC LIMIT ?1")?;
    assets
        .query_map([limit], |row| uuid(row, 0))?
        .map(|asset| {
            let asset = asset?;
            let metadata = files.query_map([asset.to_string()], |row| row.get(0))?.collect::<Result<_, _>>()?;
            Ok(Pending { asset, metadata })
        })
        .collect()
}

/// Records what the files of a pending asset say, for clients to hear of only where that is news.
pub fn record(conn: &Connection, asset: Uuid, files: &[Labels]) -> rusqlite::Result<()> {
    let mut news = false;
    for labels in files {
        news |= add(conn, asset, labels)?;
    }
    if news {
        touch(conn, asset)?;
    }
    super::sidecars::settle(conn, asset)?;
    conn.execute("DELETE FROM asset_labels_pending WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}
