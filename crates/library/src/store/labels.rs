//! The stars and keywords of photos, as the server has them and the user changes them.

use std::collections::HashMap;

use elea_protocol::Keyword;
use rusqlite::{Connection, OptionalExtension, params};

use super::{Store, insert_changes, json_list, lock, visible};
use crate::changes::Change;
use crate::error::Result;
use crate::model::Labels;

impl Store {
    /// The stars and keywords of an asset; `None` as long as the server told those of no asset at all.
    pub fn labels(&self, key: i64) -> Result<Option<Labels>> {
        let sql = "SELECT rating, keywords FROM assets WHERE key = ?1 AND (SELECT tells_labels FROM sync_state)";
        let read = |row: &rusqlite::Row<'_>| Ok(Labels { stars: row.get(0)?, keywords: list(row, 1)? });
        Ok(lock(&self.reader).prepare_cached(sql)?.query_row([key], read).optional()?)
    }

    /// Whether the server has ever told the stars and keywords of an asset.
    pub fn tells_labels(&self) -> Result<bool> {
        Ok(lock(&self.reader).query_row("SELECT tells_labels FROM sync_state", [], |row| row.get(0))?)
    }

    /// The keywords of what the timeline shows, the one with the most photos first, each as most of them spell it.
    pub fn keywords(&self) -> Result<Vec<String>> {
        let sql = format!(
            "SELECT k.value, count(*) FROM assets a JOIN json_each(a.keywords) k
             WHERE a.keywords != '[]' AND {} GROUP BY k.value ORDER BY 2 DESC, 1",
            visible("a")
        );
        let connection = lock(&self.reader);
        let mut select = connection.prepare_cached(&sql)?;
        let spellings = select.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
        let mut keywords: Vec<(String, i64)> = Vec::new();
        let mut places = HashMap::new();
        for spelling in spellings {
            let (name, count) = spelling?;
            let place = *places.entry(keyword_key(&name)).or_insert(keywords.len());
            match keywords.get_mut(place) {
                Some((_, total)) => *total += count,
                None => keywords.push((name, count)),
            }
        }
        keywords.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
        Ok(keywords.into_iter().map(|(name, _)| name).collect())
    }

    /// Gives an asset so many stars, or takes them away, and queues that where it is news.
    pub fn rate(&self, key: i64, stars: Option<u8>) -> Result<()> {
        self.relabel(key, |labels| labels.stars != stars, |id| Change::Rate { ids: vec![id], stars })
    }

    /// Says whether a keyword belongs to an asset, and queues that where it is news. One it has keeps its spelling.
    pub fn label(&self, key: i64, keyword: &Keyword, belongs: bool) -> Result<()> {
        self.relabel(
            key,
            |labels| has(&labels.keywords, &keyword.key) != belongs,
            |id| Change::Label { ids: vec![id], keyword: keyword.name.clone(), belongs },
        )
    }

    fn relabel(
        &self,
        key: i64,
        is_news: impl FnOnce(&Labels) -> bool,
        change: impl FnOnce(String) -> Change,
    ) -> Result<()> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let known = transaction
            .prepare_cached("SELECT rating, keywords, id FROM assets WHERE key = ?1")?
            .query_row([key], |row| Ok((Labels { stars: row.get(0)?, keywords: list(row, 1)? }, row.get(2)?)))
            .optional()?;
        if let Some((labels, id)) = known
            && is_news(&labels)
        {
            insert_changes(&transaction, &[change(id)])?;
            transaction.commit()?;
        }
        Ok(())
    }
}

/// Shows that a keyword belongs to assets, or that it does not.
pub(crate) fn show_keyword(
    connection: &Connection,
    ids: &[String],
    keyword: &str,
    belongs: bool,
) -> rusqlite::Result<()> {
    let key = keyword_key(keyword);
    let mut select = connection.prepare_cached("SELECT keywords FROM assets WHERE id = ?1")?;
    let mut update = connection.prepare_cached("UPDATE assets SET keywords = ?2 WHERE id = ?1")?;
    for id in ids {
        let Some(mut keywords) = select.query_row([id], |row| list(row, 0)).optional()? else { continue };
        if has(&keywords, &key) == belongs {
            continue;
        }
        if belongs {
            keywords.push(keyword.to_owned());
            keywords.sort_by_cached_key(|name| keyword_key(name));
        } else {
            keywords.retain(|name| keyword_key(name) != key);
        }
        update.execute(params![id, json_list(&keywords)])?;
    }
    Ok(())
}

fn has(keywords: &[String], key: &str) -> bool {
    keywords.iter().any(|name| keyword_key(name) == key)
}

/// As the server compares it. What it took from somewhere is a keyword.
pub(crate) fn keyword_key(name: &str) -> String {
    Keyword::new(name).map_or_else(|| name.to_owned(), |keyword| keyword.key)
}

fn list(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Vec<String>> {
    crate::changes::from_json(row.get_ref(column)?).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Command, EDITING};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::changes::Request;
    use crate::store::mirror::tests::Household;

    impl Household {
        /// Syncs a new photo with these stars and keywords and returns its key.
        fn labelled(&self, rating: Option<u8>, keywords: &[&str]) -> i64 {
            self.tell(json!({ "rating": rating, "keywords": keywords }))
        }

        /// The server says something else of a photo.
        fn relabelled(&self, key: i64, rating: Option<u8>, keywords: &[&str]) -> Value {
            let fields = json!({ "rating": rating, "keywords": keywords });
            json!({ "assets": [self.told(self.id(key), false, fields)] })
        }

        fn stars(&self, key: i64) -> Option<u8> {
            self.store.labels(key).expect("labels").expect("told").stars
        }

        fn words(&self, key: i64) -> Vec<String> {
            self.store.labels(key).expect("labels").expect("told").keywords
        }

        fn say(&self, key: i64, keyword: &str, belongs: bool) {
            self.store.label(key, &Keyword::new(keyword).expect("a keyword"), belongs).expect("label");
        }

        /// What waits to be sent, as the server gets it.
        fn waiting(&self) -> Vec<Value> {
            let connection = lock(&self.store.reader);
            let mut select = connection.prepare("SELECT change FROM changes ORDER BY id").expect("the queue");
            let changes = select.query_map([], |row| row.get::<_, Change>(0)).expect("the queue");
            let command = |change: rusqlite::Result<Change>| {
                let Some(Request::Command(request)) = change.expect("a change").request(Uuid::now_v7(), EDITING) else {
                    panic!("a command")
                };
                let (Command::SetRating(_) | Command::ChangeKeywords(_)) = &request.command else {
                    panic!("{:?}", request.command)
                };
                let mut command = serde_json::to_value(request.command).expect("json");
                command.as_object_mut().expect("an object").remove("assetIds");
                command
            };
            changes.map(command).collect()
        }
    }

    #[test]
    fn stars_count_at_once_and_only_news_is_queued() {
        let home = Household::new();
        let key = home.labelled(Some(3), &[]);
        assert_eq!(home.stars(key), Some(3));
        home.store.rate(key, Some(3)).expect("the same");
        home.store.rate(4711, Some(3)).expect("nothing there");
        assert_eq!(home.waiting(), Vec::<Value>::new());
        home.store.rate(key, Some(5)).expect("rate");
        assert_eq!(home.stars(key), Some(5));
        home.store.rate(key, None).expect("rate");
        assert_eq!(home.stars(key), None);
        assert_eq!(
            home.waiting(),
            [json!({ "type": "setRating", "rating": 5 }), json!({ "type": "setRating", "rating": null })]
        );
    }

    #[test]
    fn a_keyword_is_the_same_however_it_is_written() {
        let home = Household::new();
        let key = home.labelled(None, &["Käse", "Strand"]);
        home.say(key, "ka\u{308}se", true);
        assert_eq!((home.words(key), home.waiting().len()), (vec!["Käse".to_owned(), "Strand".to_owned()], 0));
        home.say(key, "Meer", true);
        assert_eq!(home.words(key), ["Käse", "Meer", "Strand"]);
        home.say(key, "KÄSE", false);
        assert_eq!(home.words(key), ["Meer", "Strand"]);
        assert_eq!(
            home.waiting(),
            [
                json!({ "type": "changeKeywords", "add": ["Meer"], "remove": [] }),
                json!({ "type": "changeKeywords", "add": [], "remove": ["KÄSE"] }),
            ]
        );
    }

    #[test]
    fn what_waits_stays_on_top_of_what_the_server_sends() {
        let home = Household::new();
        let key = home.labelled(Some(1), &["Strand"]);
        home.store.rate(key, Some(4)).expect("rate");
        home.say(key, "Strand", false);
        home.sync(&home.relabelled(key, Some(2), &["Berge", "Strand"]));
        assert_eq!((home.stars(key), home.words(key)), (Some(4), vec!["Berge".to_owned()]));
        home.refuse();
        assert_eq!((home.stars(key), home.words(key)), (Some(2), vec!["Berge".to_owned()]), "the keyword still waits");
        home.refuse();
        assert_eq!(home.words(key), ["Berge", "Strand"]);
    }

    #[test]
    fn what_the_server_has_makes_way_for_a_later_change_of_another_device() {
        let home = Household::new();
        let key = home.labelled(None, &[]);
        home.store.rate(key, Some(4)).expect("rate");
        let epoch = home.store.begin_refresh();
        home.send();
        home.sync_since(epoch, &home.relabelled(key, None, &[]));
        assert_eq!(home.stars(key), Some(4), "a sync that began before the server had it does not take it back");
        home.sync(&home.relabelled(key, Some(1), &[]));
        assert_eq!(home.stars(key), Some(1));
    }

    #[test]
    fn a_refused_deletion_brings_a_photo_back_with_its_labels() {
        let home = Household::new();
        let key = home.labelled(Some(2), &["Strand"]);
        home.store.rate(key, Some(5)).expect("rate");
        home.store.enqueue(&[Change::Delete { ids: vec![home.id(key).to_string()] }]).expect("delete");
        assert_eq!(home.store.labels(key).expect("labels"), None);
        let last = lock(&home.store.reader).query_row("SELECT max(id) FROM changes", [], |row| row.get(0));
        home.store.reject(last.expect("the deletion")).expect("reject");
        assert_eq!((home.stars(key), home.words(key)), (Some(5), vec!["Strand".to_owned()]));
        home.refuse();
        assert_eq!(home.stars(key), Some(2));
    }

    #[test]
    fn knows_the_keywords_in_use_the_usual_ones_first() {
        let home = Household::new();
        for keywords in [&["Berge", "strand"][..], &["Strand"], &["Strand", "Wald"], &["Berge"]] {
            home.labelled(None, keywords);
        }
        let hidden = home.labelled(None, &["Geheim"]);
        home.store
            .enqueue(&[Change::Archive { ids: vec![home.id(hidden).to_string()], archived: true }])
            .expect("archive");
        assert_eq!(home.store.keywords().expect("keywords"), ["Strand", "Berge", "Wald"]);
    }

    #[test]
    fn labels_are_not_said_as_long_as_no_server_told_them() {
        let home = Household::new();
        let key = home.tell(json!({}));
        assert_eq!((home.store.labels(key).expect("labels"), home.store.tells_labels().expect("tells")), (None, false));
        home.labelled(None, &[]);
        assert!(home.store.tells_labels().expect("tells"));
        assert_eq!(home.store.labels(key).expect("labels"), Some(Labels::default()));
        home.store.clear().expect("clear");
        assert!(!home.store.tells_labels().expect("tells"), "another server may be next");
    }
}
