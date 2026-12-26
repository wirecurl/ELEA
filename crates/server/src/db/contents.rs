//! What photos show, as a rule finds it by their embeddings and as members of their library correct it.
//!
//! What holds in the end is in `asset_traits`, where everything else looks it up: what somebody chose, else what was
//! found. [`settle`] is the one place that decides it.

use std::collections::BTreeSet;

use elea_protocol::PhotoContent;
use rusqlite::{Connection, named_params};
use uuid::Uuid;

use super::assets::touch;
use super::{embeddings, uuid};

/// A photo the rule has not looked at.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsorted {
    pub asset: Uuid,
    /// Tells the embedding from a later one of the same photo.
    pub seq: i64,
    /// `None` when the thumbnail could not be embedded.
    pub vector: Option<Vec<f32>>,
}

/// What `rule` found in a photo with an embedding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sorted {
    pub asset: Uuid,
    pub seq: i64,
    pub contents: BTreeSet<PhotoContent>,
}

fn name(content: PhotoContent) -> &'static str {
    match content {
        PhotoContent::Document => "document",
        PhotoContent::Receipt => "receipt",
        PhotoContent::Handwriting => "handwriting",
        PhotoContent::Illustration => "illustration",
    }
}

/// The cross join keeps SQLite from sorting all embeddings, which are large, to find the newest.
const UNSORTED: &str = "SELECT a.id, e.seq, e.vector FROM assets a CROSS JOIN embeddings e ON e.asset_id = a.id \
     WHERE a.kind = 'image' AND e.model = :embedder \
       AND NOT EXISTS (SELECT 1 FROM photo_contents c WHERE c.asset_id = a.id AND c.model = :rule) \
     ORDER BY a.id DESC LIMIT :limit";

/// Up to `limit` photos with an embedding of `embedder` that `rule` has not looked at, the newest first.
pub fn unsorted(conn: &Connection, rule: &str, embedder: &str, limit: u32) -> rusqlite::Result<Vec<Unsorted>> {
    let mut statement = conn.prepare(UNSORTED)?;
    statement
        .query_map(named_params! { ":embedder": embedder, ":rule": rule, ":limit": limit }, |row| {
            Ok(Unsorted { asset: uuid(row, 0)?, seq: row.get(1)?, vector: embeddings::vector(row, 2)? })
        })?
        .collect()
}

/// Stores what `rule` found. A photo that was embedded again or purged meanwhile is left out.
pub fn record(conn: &Connection, rule: &str, sorted: &[Sorted]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "INSERT OR REPLACE INTO photo_contents (asset_id, model, document, receipt, handwriting, illustration) \
         SELECT asset_id, ?3, ?4, ?5, ?6, ?7 FROM embeddings WHERE asset_id = ?1 AND seq = ?2",
    )?;
    let mut recorded = Vec::with_capacity(sorted.len());
    for Sorted { asset, seq, contents } in sorted {
        let [document, receipt, handwriting, illustration] =
            PhotoContent::ALL.map(|content| contents.contains(&content));
        let row = (asset.to_string(), seq, rule, document, receipt, handwriting, illustration);
        if statement.execute(row)? > 0 {
            recorded.push(*asset);
        }
    }
    drop(statement);
    settle(conn, &recorded)
}

/// Notes that the photos show `content` or do not, whatever a rule says.
pub fn choose(conn: &Connection, assets: &[Uuid], content: PhotoContent, belongs: bool) -> rusqlite::Result<()> {
    for asset in assets {
        conn.execute(
            "INSERT INTO content_choices (asset_id, content, belongs) VALUES (?1, ?2, ?3) \
             ON CONFLICT (asset_id, content) DO UPDATE SET belongs = excluded.belongs",
            (asset.to_string(), name(content), belongs),
        )?;
    }
    settle(conn, assets)
}

/// What decides about an asset.
struct Known {
    asset: Uuid,
    /// `None` while no rule has looked at the photo it shows now.
    found: Option<BTreeSet<PhotoContent>>,
    holds: BTreeSet<PhotoContent>,
    chosen: BTreeSet<PhotoContent>,
    refused: BTreeSet<PhotoContent>,
    screenshot: bool,
}

impl Known {
    /// A receipt is found again among the receipts, and a screenshot among the screenshots, so neither counts as a
    /// document unless somebody says so.
    fn settled(&self) -> BTreeSet<PhotoContent> {
        let found = self.found.as_ref().unwrap_or(&self.holds);
        let mut settled: BTreeSet<_> = (found - &self.refused).union(&self.chosen).copied().collect();
        if (self.screenshot || settled.contains(&PhotoContent::Receipt))
            && !self.chosen.contains(&PhotoContent::Document)
        {
            settled.remove(&PhotoContent::Document);
        }
        settled
    }
}

/// Works out again what each of `assets` shows, and has clients hear of those of which that is news.
pub fn settle(conn: &Connection, assets: &[Uuid]) -> rusqlite::Result<()> {
    for known in known(conn, assets)? {
        let settled = known.settled();
        if settled == known.holds {
            continue;
        }
        let id = known.asset.to_string();
        for gone in &known.holds - &settled {
            conn.execute("DELETE FROM asset_traits WHERE trait = ?1 AND asset_id = ?2", (name(gone), &id))?;
        }
        for new in &settled - &known.holds {
            conn.execute("INSERT INTO asset_traits (trait, asset_id) VALUES (?1, ?2)", (name(new), &id))?;
        }
        touch(conn, known.asset)?;
    }
    Ok(())
}

fn known(conn: &Connection, assets: &[Uuid]) -> rusqlite::Result<Vec<Known>> {
    let ids = serde_json::to_string(assets).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let mut statement = conn.prepare(
        "SELECT a.id, c.asset_id IS NOT NULL, \
           concat_ws(' ', iif(c.document, 'document', NULL), iif(c.receipt, 'receipt', NULL), \
             iif(c.handwriting, 'handwriting', NULL), iif(c.illustration, 'illustration', NULL)), \
           (SELECT group_concat(trait, ' ') FROM asset_traits WHERE asset_id = a.id), \
           (SELECT group_concat(content, ' ') FROM content_choices WHERE asset_id = a.id AND belongs), \
           (SELECT group_concat(content, ' ') FROM content_choices WHERE asset_id = a.id AND NOT belongs) \
         FROM json_each(?1) j JOIN assets a ON a.id = j.value LEFT JOIN photo_contents c ON c.asset_id = a.id",
    )?;
    statement
        .query_map([ids], |row| {
            let names =
                |index: usize| Ok::<_, rusqlite::Error>(row.get::<_, Option<String>>(index)?.unwrap_or_default());
            let traits = names(3)?;
            Ok(Known {
                asset: uuid(row, 0)?,
                found: if row.get(1)? { Some(among(&names(2)?)) } else { None },
                holds: among(&traits),
                chosen: among(&names(4)?),
                refused: among(&names(5)?),
                screenshot: traits.split(' ').any(|name| name == "screenshot"),
            })
        })?
        .collect()
}

/// The contents among `names`, which other traits may stand between.
fn among(names: &str) -> BTreeSet<PhotoContent> {
    PhotoContent::ALL.into_iter().filter(|&content| names.split(' ').any(|other| other == name(content))).collect()
}

/// Has `asset` looked at again once its picture was rendered. What was found in it holds until then, unless it is
/// `another` picture.
pub fn rescan(conn: &Connection, asset: Uuid, another: bool) -> rusqlite::Result<()> {
    let id = asset.to_string();
    conn.execute("DELETE FROM photo_contents WHERE asset_id = ?1", [&id])?;
    if another {
        let dropped = conn.execute(
            "DELETE FROM asset_traits WHERE asset_id = ?1 \
             AND trait IN ('document', 'receipt', 'handwriting', 'illustration') \
             AND trait NOT IN (SELECT content FROM content_choices WHERE asset_id = ?1 AND belongs)",
            [&id],
        )?;
        if dropped > 0 {
            touch(conn, asset)?;
        }
    }
    Ok(())
}

/// Gives the `copy` of an asset what was found in it and said about it.
pub(super) fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    let ids = (asset.to_string(), copy.to_string());
    conn.execute(
        "INSERT INTO photo_contents (asset_id, model, document, receipt, handwriting, illustration) \
         SELECT ?2, model, document, receipt, handwriting, illustration FROM photo_contents WHERE asset_id = ?1",
        (&ids.0, &ids.1),
    )?;
    conn.execute(
        "INSERT INTO content_choices (asset_id, content, belongs) \
         SELECT ?2, content, belongs FROM content_choices WHERE asset_id = ?1",
        (&ids.0, &ids.1),
    )?;
    Ok(())
}

/// Lets the kept one of several duplicates take over what was said about the others and not about itself. Where they
/// differ, what the photo shows counts.
pub(super) fn take_over(conn: &Connection, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<()> {
    let others =
        serde_json::to_string(others).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    conn.execute(
        "INSERT INTO content_choices (asset_id, content, belongs) \
         SELECT ?1, content, max(belongs) FROM content_choices \
           WHERE asset_id IN (SELECT value FROM json_each(?2)) GROUP BY content \
         ON CONFLICT DO NOTHING",
        (kept.to_string(), others),
    )?;
    settle(conn, &[kept])
}

#[cfg(test)]
mod tests {
    use super::UNSORTED;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn the_newest_are_found_without_sorting_all() {
        let plan = TestApp::new().query_plan(UNSORTED.to_owned()).await;
        assert!(!plan.iter().any(|step| step.contains("TEMP B-TREE")), "{plan:?}");
    }
}
