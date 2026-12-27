//! The stars and keywords of photos, as the server has them and the user changes them.

use std::collections::{BTreeMap, HashMap};

use elea_protocol::Keyword;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{Store, insert_changes, json_list, lock, visible};
use crate::changes::Change;
use crate::error::Result;
use crate::labels::LabelsRestored;
use crate::model::{LabelShares, Labels};

/// As [`crate::LabelChange`], with keywords the server takes.
pub(crate) struct Relabelling {
    pub stars: Option<u8>,
    pub add: Vec<Keyword>,
    pub remove: Vec<Keyword>,
}

/// Assets that all had the same stars and keywords and now all have the same others.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Relabelled {
    pub before: Labels,
    pub after: Labels,
    pub ids: Vec<String>,
}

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
        self.relabel_one(key, |labels| labels.stars != stars, |id| Change::Rate { ids: vec![id], stars })
    }

    /// Says whether a keyword belongs to an asset, and queues that where it is news. One it has keeps its spelling.
    pub fn label(&self, key: i64, keyword: &Keyword, belongs: bool) -> Result<()> {
        self.relabel_one(
            key,
            |labels| has(&labels.keywords, &keyword.key) != belongs,
            |id| Change::Label { ids: vec![id], keyword: keyword.name.clone(), belongs },
        )
    }

    /// What those of the assets have that are not in the trash.
    pub fn label_shares(&self, keys: &[i64]) -> Result<LabelShares> {
        let found = labels_of(&lock(&self.reader), Named::Keys(keys))?;
        let mut stars = BTreeMap::new();
        let mut keywords = BTreeMap::new();
        for (_, labels) in &found {
            *stars.entry(labels.stars).or_insert(0) += 1;
            for name in &labels.keywords {
                keywords.entry(keyword_key(name)).or_insert((name, 0)).1 += 1;
            }
        }
        Ok(LabelShares {
            assets: found.len(),
            stars: stars.into_iter().rev().collect(),
            keywords: keywords.into_values().map(|(name, count)| (name.clone(), count)).collect(),
        })
    }

    /// Changes the same assets where it is news, in changes of at most `most`, and tells what became of them.
    pub fn relabel(&self, keys: &[i64], change: &Relabelling, most: usize) -> Result<Vec<Relabelled>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let before = labels_of(&transaction, Named::Keys(keys))?;
        let with = |is_news: &dyn Fn(&Labels) -> bool| -> Vec<String> {
            before.iter().filter(|(_, labels)| is_news(labels)).map(|(id, _)| id.clone()).collect()
        };
        if let Some(stars) = change.stars {
            let stars = Some(stars).filter(|&stars| stars > 0);
            queue(&transaction, Change::Rate { ids: with(&|labels| labels.stars != stars), stars }, most)?;
        }
        for (keywords, belongs) in [(&change.remove, false), (&change.add, true)] {
            for keyword in keywords {
                let ids = with(&|labels| has(&labels.keywords, &keyword.key) != belongs);
                queue(&transaction, Change::Label { ids, keyword: keyword.name.clone(), belongs }, most)?;
            }
        }
        let ids: Vec<String> = before.iter().map(|(id, _)| id.clone()).collect();
        let after: HashMap<_, _> = labels_of(&transaction, Named::Ids(&ids))?.into_iter().collect();
        transaction.commit()?;
        let mut changed: Vec<Relabelled> = Vec::new();
        let mut places = HashMap::new();
        for (id, had) in before {
            let Some(has) = after.get(&id).filter(|has| !is_same(has, &had)) else { continue };
            let place = *places.entry((had.clone(), has.clone())).or_insert(changed.len());
            match changed.get_mut(place) {
                Some(group) => group.ids.push(id),
                None => changed.push(Relabelled { before: had, after: has.clone(), ids: vec![id] }),
            }
        }
        Ok(changed)
    }

    /// Gives each asset back what it had, unless it has something else since.
    pub fn undo_labels(&self, changed: &[Relabelled], most: usize) -> Result<LabelsRestored> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let mut restored = LabelsRestored::default();
        for Relabelled { before, after, ids } in changed {
            let found = labels_of(&transaction, Named::Ids(ids))?;
            let still: Vec<String> =
                found.into_iter().filter(|(_, now)| is_same(now, after)).map(|(id, _)| id).collect();
            restored.back += still.len();
            restored.kept += ids.len() - still.len();
            if before.stars != after.stars {
                queue(&transaction, Change::Rate { ids: still.clone(), stars: before.stars }, most)?;
            }
            for (from, to, belongs) in [(after, before, false), (before, after, true)] {
                for name in from.keywords.iter().filter(|name| !has(&to.keywords, &keyword_key(name))) {
                    let change = Change::Label { ids: still.clone(), keyword: name.clone(), belongs };
                    queue(&transaction, change, most)?;
                }
            }
        }
        transaction.commit()?;
        Ok(restored)
    }

    fn relabel_one(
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

#[derive(Clone, Copy)]
enum Named<'a> {
    Keys(&'a [i64]),
    Ids(&'a [String]),
}

/// The ids and labels of those of the assets that are not in the trash, in the order they are named in.
fn labels_of(connection: &Connection, assets: Named<'_>) -> Result<Vec<(String, Labels)>> {
    let (column, named) = match assets {
        Named::Keys(keys) => ("key", serde_json::Value::from(keys).to_string()),
        Named::Ids(ids) => ("id", json_list(ids)),
    };
    let sql = format!(
        "SELECT a.id, a.rating, a.keywords FROM json_each(?1) n JOIN assets a ON a.{column} = n.value
         WHERE a.is_trashed = 0 ORDER BY n.key"
    );
    let mut select = connection.prepare_cached(&sql)?;
    let found =
        select.query_map([named], |row| Ok((row.get(0)?, Labels { stars: row.get(1)?, keywords: list(row, 2)? })))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Applies a change and queues it in parts, unless it is one to nothing.
fn queue(transaction: &Transaction<'_>, change: Change, most: usize) -> Result<()> {
    let is_empty = matches!(&change, Change::Rate { ids, .. } | Change::Label { ids, .. } if ids.is_empty());
    if is_empty { Ok(()) } else { insert_changes(transaction, &change.split(most)) }
}

/// Whether these are the same stars and keywords, however those are written.
fn is_same(one: &Labels, other: &Labels) -> bool {
    one.stars == other.stars
        && one.keywords.len() == other.keywords.len()
        && one.keywords.iter().all(|name| has(&other.keywords, &keyword_key(name)))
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

    fn named(names: &[&str]) -> Vec<Keyword> {
        names.iter().map(|name| Keyword::new(name).expect("a keyword")).collect()
    }

    fn relabelling(stars: Option<u8>, add: &[&str], remove: &[&str]) -> Relabelling {
        Relabelling { stars, add: named(add), remove: named(remove) }
    }

    fn count(changed: &[Relabelled]) -> usize {
        changed.iter().map(|changed| changed.ids.len()).sum()
    }

    /// Three photos with something in common and something not.
    fn three(home: &Household) -> [i64; 3] {
        [home.labelled(Some(5), &["Strand", "Zoo"]), home.labelled(Some(2), &["STRAND"]), home.labelled(None, &[])]
    }

    #[test]
    fn says_how_many_have_what() {
        let home = Household::new();
        let keys = three(&home);
        let shares = home.store.label_shares(&keys).expect("shares");
        assert_eq!((shares.assets, shares.stars), (3, vec![(Some(5), 1), (Some(2), 1), (None, 1)]));
        assert_eq!(shares.keywords, [("Strand".to_owned(), 2), ("Zoo".to_owned(), 1)]);
        home.store.enqueue(&[Change::Trash { ids: vec![home.id(keys[0]).to_string()] }]).expect("trash");
        assert_eq!(home.store.label_shares(&keys).expect("shares").assets, 2, "what is in the trash cannot be changed");
        assert_eq!(home.store.label_shares(&[4711]).expect("shares"), LabelShares::default());
    }

    #[test]
    fn several_photos_change_in_what_is_named_and_each_gets_back_what_it_had() {
        let home = Household::new();
        let keys = three(&home);
        let change = relabelling(Some(3), &["strand"], &["zoo"]);
        let changed = home.store.relabel(&keys, &change, 1000).expect("relabel");
        assert_eq!(count(&changed), 3);
        assert_eq!(keys.map(|key| home.stars(key)), [Some(3); 3]);
        assert_eq!(keys.map(|key| home.words(key)), [["Strand"], ["STRAND"], ["strand"]], "each keeps its spelling");

        let restored = home.store.undo_labels(&changed, 1000).expect("undo");
        assert_eq!(restored, LabelsRestored { back: 3, kept: 0 });
        assert_eq!(keys.map(|key| home.stars(key)), [Some(5), Some(2), None]);
        assert_eq!(keys.map(|key| home.words(key).join(" ")), ["Strand Zoo", "STRAND", ""]);
    }

    #[test]
    fn takes_the_stars_of_all_away() {
        let home = Household::new();
        let keys = three(&home);
        let changed = home.store.relabel(&keys, &relabelling(Some(0), &[], &[]), 1000).expect("relabel");
        assert_eq!((count(&changed), keys.map(|key| home.stars(key))), (2, [None; 3]), "one had none");
    }

    #[test]
    fn nothing_is_said_or_queued_where_all_is_like_that_already() {
        let home = Household::new();
        let key = three(&home)[0];
        let same = relabelling(Some(5), &["ZOO"], &["Boot"]);
        assert_eq!(home.store.relabel(&[key], &same, 1000).expect("the same"), []);
        assert_eq!(home.waiting(), Vec::<Value>::new());
    }

    #[test]
    fn undoing_leaves_alone_what_was_changed_since_or_is_gone_and_says_so() {
        let home = Household::new();
        let keys = three(&home);
        let changed = home.store.relabel(&keys, &relabelling(Some(4), &[], &[]), 1000).expect("relabel");
        home.say(keys[0], "Boot", true);
        home.store.enqueue(&[Change::Trash { ids: vec![home.id(keys[1]).to_string()] }]).expect("trash");
        let restored = home.store.undo_labels(&changed, 1000).expect("undo");
        assert_eq!(restored, LabelsRestored { back: 1, kept: 2 });
        assert_eq!((home.stars(keys[0]), home.stars(keys[2])), (Some(4), None));
        let again = home.store.undo_labels(&changed, 1000).expect("undo");
        assert_eq!(again, LabelsRestored { back: 0, kept: 3 }, "nothing is left to do");
    }

    #[test]
    fn undoing_still_works_once_the_server_has_the_change() {
        let home = Household::new();
        let key = home.labelled(None, &[]);
        let changed = home.store.relabel(&[key], &relabelling(Some(4), &["Boot"], &[]), 1000).expect("relabel");
        let epoch = home.store.begin_refresh();
        home.send();
        home.send();
        home.sync_since(epoch, &home.relabelled(key, Some(4), &["Boot"]));
        let restored = home.store.undo_labels(&changed, 1000).expect("undo");
        assert_eq!(restored, LabelsRestored { back: 1, kept: 0 });
        assert_eq!((home.stars(key), home.words(key)), (None, Vec::new()));
    }

    #[test]
    fn asks_the_server_for_no_more_photos_at_once_than_it_takes() {
        let home = Household::new();
        let keys = three(&home);
        let changed = home.store.relabel(&keys, &relabelling(Some(1), &[], &[]), 2).expect("relabel");
        assert_eq!((count(&changed), home.waiting().len()), (3, 2));
        home.store.undo_labels(&changed, 2).expect("undo");
        assert_eq!(home.waiting().len(), 5, "one more for each that had others");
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
