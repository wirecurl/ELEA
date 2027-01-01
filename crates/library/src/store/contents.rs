//! What photos show, as the server recognised it and whoever may change them corrects it.

use elea_protocol::PhotoContent;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use super::collections::Trait;
use super::{Store, insert_changes, json_list, lock};
use crate::changes::Change;
use crate::error::Result;

/// What was said of photos that showed the opposite before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Said {
    pub content: PhotoContent,
    pub belongs: bool,
    pub ids: Vec<String>,
}

impl Said {
    fn change(self) -> Change {
        let Self { content, belongs, ids } = self;
        Change::Content { ids, content, belongs }
    }
}

/// What the server takes a correction of, among the assets it told of.
const CORRECTABLE: &str = "is_video = 0 AND is_trashed = 0 AND traits IS NOT NULL";

impl Store {
    /// What a photo shows; `None` for a video and as long as the server told that of no photo at all.
    pub fn contents(&self, key: i64) -> Result<Option<Vec<PhotoContent>>> {
        let sql = "SELECT traits FROM assets WHERE key = ?1 AND is_video = 0 AND traits IS NOT NULL
            AND (SELECT tells_contents FROM sync_state)";
        let traits = lock(&self.reader).prepare_cached(sql)?.query_row([key], |row| row.get(0)).optional()?;
        Ok(traits.map(contents_of))
    }

    /// Whether the server found a QR code in a photo.
    pub fn shows_code(&self, key: i64) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM assets WHERE key = ?1 AND traits & ?2 != 0)";
        Ok(lock(&self.reader).prepare_cached(sql)?.query_row(params![key, Trait::QR_CODE], |row| row.get(0))?)
    }

    /// Says of those of the photos with `keys` that show `content` that they do not, and queues that in parts of at
    /// most `most`.
    pub fn deny_content(&self, keys: &[i64], content: PhotoContent, most: usize) -> Result<Vec<Said>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let ids: Vec<String> = {
            let sql = format!(
                "SELECT a.id FROM json_each(?1) k JOIN assets a ON a.key = k.value
                 WHERE {CORRECTABLE} AND a.traits & ?2 != 0 ORDER BY k.key"
            );
            let keys = serde_json::Value::from(keys).to_string();
            let mut find = transaction.prepare_cached(&sql)?;
            let found = find.query_map(params![keys, Trait::of_content(content)], |row| row.get(0))?;
            found.collect::<rusqlite::Result<_>>()?
        };
        let said = if ids.is_empty() { Vec::new() } else { vec![Said { content, belongs: false, ids }] };
        say(&transaction, said.clone(), most)?;
        transaction.commit()?;
        Ok(said)
    }

    /// Says that a photo shows just `shows`, and queues what is new of that.
    pub fn recognise(&self, key: i64, shows: &[PhotoContent]) -> Result<Vec<Said>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let known: Option<(String, u32)> = transaction
            .prepare_cached(&format!("SELECT id, traits FROM assets WHERE key = ?1 AND {CORRECTABLE}"))?
            .query_row([key], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((id, traits)) = known else { return Ok(Vec::new()) };
        let before = contents_of(traits);
        let one = |content, belongs| Said { content, belongs, ids: vec![id.clone()] };
        let news = PhotoContent::ALL.into_iter().filter(|content| shows.contains(content) != before.contains(content));
        let said: Vec<Said> = news.map(|content| one(content, shows.contains(&content))).collect();
        // One found to be a document, too, shows only as a receipt. It would turn into a document once it is no
        // receipt, so it is said to be neither. Undoing leaves that, as nothing showed of it.
        let is_document = before.contains(&PhotoContent::Document) || shows.contains(&PhotoContent::Document);
        if !is_document && said.contains(&one(PhotoContent::Receipt, false)) {
            say(&transaction, vec![one(PhotoContent::Document, false)], 1)?;
        }
        say(&transaction, said.clone(), 1)?;
        transaction.commit()?;
        Ok(said)
    }

    /// Takes back what was said, as far as it is so still.
    pub fn undo_contents(&self, said: Vec<Said>, most: usize) -> Result<()> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        for Said { content, belongs, ids } in said {
            let ids = {
                let sql = format!(
                    "SELECT a.id FROM json_each(?1) i JOIN assets a ON a.id = i.value
                     WHERE {CORRECTABLE} AND (a.traits & ?2 != 0) = ?3 ORDER BY i.key"
                );
                let mut find = transaction.prepare_cached(&sql)?;
                let still =
                    find.query_map(params![json_list(&ids), Trait::of_content(content), belongs], |r| r.get(0))?;
                still.collect::<rusqlite::Result<Vec<String>>>()?
            };
            if !ids.is_empty() {
                say(&transaction, vec![Said { content, belongs: !belongs, ids }], most)?;
            }
        }
        transaction.commit()?;
        Ok(())
    }
}

fn contents_of(traits: u32) -> Vec<PhotoContent> {
    PhotoContent::ALL.into_iter().filter(|&content| traits & Trait::of_content(content) != 0).collect()
}

fn say(transaction: &Transaction<'_>, said: Vec<Said>, most: usize) -> Result<()> {
    said.into_iter().try_for_each(|said| insert_changes(transaction, &said.change().split(most)))
}

/// Shows that photos show `content` or do not. As on the server, one that is a receipt is found among those and no
/// longer among the documents, unless somebody says that it is one.
pub(crate) fn show_content(
    connection: &Connection,
    ids: &[String],
    content: PhotoContent,
    belongs: bool,
) -> rusqlite::Result<()> {
    let ids = json_list(ids);
    connection
        .prepare_cached(
            "UPDATE assets SET traits = iif(?3, traits | ?2, traits & ~?2)
             WHERE id IN (SELECT value FROM json_each(?1)) AND traits IS NOT NULL",
        )?
        .execute(params![ids, Trait::of_content(content), belongs])?;
    if content == PhotoContent::Receipt {
        connection
            .prepare_cached(
                "UPDATE assets SET traits = (traits & ~?2) | iif(?3, 0, server_traits & ?2)
                 WHERE id IN (SELECT value FROM json_each(?1)) AND traits IS NOT NULL AND id NOT IN (
                    SELECT i.value FROM (
                        SELECT change FROM changes
                        WHERE change ->> '$.kind' = 'content' AND change ->> '$.content' = 'document') c,
                        json_each(c.change, '$.ids') i)",
            )?
            .execute(params![ids, Trait::of_content(PhotoContent::Document), belongs])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Collection, Command, EDITING};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::changes::Request;
    use crate::model::LibraryFilter;
    use crate::store::mirror::tests::Household;

    use PhotoContent::{Document, Handwriting, Illustration, Receipt};

    /// What the server says of a photo.
    fn showing(contents: &[PhotoContent]) -> Value {
        let mut traits = json!({ "selfie": false, "document": false, "receipt": false, "qrCode": false });
        for content in contents {
            let Ok(Value::String(name)) = serde_json::to_value(content) else { panic!("{content:?}") };
            traits[name] = json!(true);
        }
        json!({ "traits": traits })
    }

    impl Household {
        fn shows(&self, key: i64) -> Vec<PhotoContent> {
            self.store.contents(key).expect("contents").expect("told")
        }

        /// The server says something else of a photo.
        fn found(&self, key: i64, contents: &[PhotoContent]) {
            self.sync(&json!({ "assets": [self.told(self.id(key), false, showing(contents))] }));
        }

        /// What waits to be sent, as the server gets it.
        fn queued(&self) -> Vec<(usize, PhotoContent, bool)> {
            let connection = lock(&self.store.reader);
            let mut select = connection.prepare("SELECT change FROM changes ORDER BY id").expect("the queue");
            let changes = select.query_map([], |row| row.get::<_, Change>(0)).expect("the queue");
            let said = |change: rusqlite::Result<Change>| {
                let Some(Request::Command(request)) = change.expect("a change").request(Uuid::now_v7(), EDITING) else {
                    panic!("a command")
                };
                let Command::SetContent(said) = request.command else { panic!("{:?}", request.command) };
                (said.asset_ids.len(), said.content, said.belongs)
            };
            changes.map(said).collect()
        }
    }

    #[test]
    fn a_correction_counts_at_once_and_is_taken_back() {
        let home = Household::new();
        let [receipt, other] = [&[Receipt][..], &[]].map(|contents| home.tell(showing(contents)));
        let denied = home.store.deny_content(&[receipt, other], Receipt, 1000).expect("deny");
        assert_eq!(home.queued(), [(1, Receipt, false)], "the other shows none");
        assert_eq!(home.in_all(Collection::Receipts), Vec::<i64>::new());
        home.assert_agrees();

        home.store.undo_contents(denied, 1000).expect("undo");
        assert_eq!(home.queued(), [(1, Receipt, false), (1, Receipt, true)]);
        assert_eq!(home.in_all(Collection::Receipts), [receipt]);

        let said = home.store.recognise(other, &[Handwriting, Illustration]).expect("recognise");
        assert_eq!(home.shows(other), [Handwriting, Illustration]);
        assert_eq!(home.in_all(Collection::Illustrations), [other]);
        assert_eq!(home.store.recognise(other, &[Illustration, Handwriting]).expect("the same"), Vec::<Said>::new());
        home.store.undo_contents(said, 1000).expect("undo");
        assert_eq!(home.shows(other), []);
        home.assert_agrees();
    }

    #[test]
    fn taking_back_leaves_what_somebody_said_since() {
        let home = Household::new();
        let photos = [0, 1].map(|_| home.tell(showing(&[Receipt])));
        let denied = home.store.deny_content(&photos, Receipt, 1000).expect("deny");
        home.store.recognise(photos[0], &[Receipt]).expect("recognise");
        home.store.undo_contents(denied, 1000).expect("undo");
        assert_eq!(home.queued(), [(2, Receipt, false), (1, Receipt, true), (1, Receipt, true)]);
        assert_eq!(home.in_all(Collection::Receipts), [photos[1], photos[0]]);
    }

    #[test]
    fn a_receipt_is_no_document_unless_somebody_says_so() {
        let home = Household::new();
        let key = home.tell(showing(&[Document]));
        let said = home.store.recognise(key, &[Document, Receipt]).expect("recognise");
        assert_eq!(home.queued(), [(1, Receipt, true)]);
        assert_eq!(home.shows(key), [Receipt], "as the server will have it");
        home.sync(&json!({}));
        assert_eq!(home.shows(key), [Receipt], "also when it is applied again");
        home.store.undo_contents(said, 1000).expect("undo");
        assert_eq!(home.shows(key), [Document]);

        home.store.recognise(key, &[Receipt]).expect("recognise");
        assert_eq!(home.shows(key), [Receipt]);
        home.store.recognise(key, &[Document, Receipt]).expect("recognise");
        assert_eq!(home.shows(key), [Document, Receipt], "somebody said both");
        home.found(key, &[Document]);
        assert_eq!(home.shows(key), [Document, Receipt], "still, whatever the server finds");
        home.store.deny_content(&[key], Receipt, 1000).expect("deny");
        assert_eq!(home.shows(key), [Document]);
    }

    #[test]
    fn a_photo_that_is_no_receipt_does_not_turn_into_a_document() {
        let home = Household::new();
        let key = home.tell(showing(&[Receipt]));
        let said = home.store.recognise(key, &[]).expect("recognise");
        assert_eq!(home.queued(), [(1, Document, false), (1, Receipt, false)]);
        home.store.undo_contents(said, 1000).expect("undo");
        assert_eq!(home.queued()[2..], [(1, Receipt, true)], "nothing showed of the other");

        let key = home.tell(showing(&[Receipt]));
        home.store.recognise(key, &[Document]).expect("recognise");
        assert_eq!(home.queued()[3..], [(1, Document, true), (1, Receipt, false)]);
        assert_eq!(home.shows(key), [Document]);
        let key = home.tell(showing(&[Document, Receipt]));
        home.store.recognise(key, &[Document]).expect("recognise");
        assert_eq!(home.queued()[5..], [(1, Receipt, false)]);
    }

    #[test]
    fn a_refused_correction_shows_what_the_server_has_by_now() {
        let home = Household::new();
        let key = home.tell(showing(&[Receipt]));
        home.store.deny_content(&[key], Receipt, 1000).expect("deny");
        home.found(key, &[Receipt, Handwriting]);
        assert_eq!(home.shows(key), [Handwriting], "still queued");
        home.refuse();
        assert_eq!(home.shows(key), [Receipt, Handwriting]);
        home.assert_agrees();
    }

    #[test]
    fn a_correction_the_server_has_makes_way_for_a_later_one_of_another_device() {
        let home = Household::new();
        let key = home.tell(showing(&[Receipt]));
        home.store.deny_content(&[key], Receipt, 1000).expect("deny");
        let epoch = home.store.begin_refresh();
        home.send();
        let page = json!({ "assets": [home.told(home.id(key), false, showing(&[Receipt]))] });
        home.sync_since(epoch, &page);
        assert_eq!(home.shows(key), [], "a sync that began before the server had it does not take it back");
        home.sync(&page);
        assert_eq!(home.shows(key), [Receipt]);
    }

    #[test]
    fn a_photo_left_out_of_a_correction_shows_as_the_server_has_it() {
        let home = Household::new();
        let [gone, stays] = [0, 1].map(|_| home.tell(showing(&[Receipt])));
        home.store.deny_content(&[gone, stays], Receipt, 1000).expect("deny");
        let (id, _) = home.store.next_change().expect("next").expect("queued");
        assert!(home.store.leave_out(id, &[home.id(gone)]).expect("leave out"));
        assert_eq!((home.shows(gone), home.shows(stays)), (vec![Receipt], vec![]));
    }

    #[test]
    fn a_refused_deletion_brings_a_photo_back_with_its_correction_and_what_the_server_said() {
        let home = Household::new();
        let key = home.tell(showing(&[Receipt]));
        home.store.deny_content(&[key], Receipt, 1000).expect("deny");
        home.store.enqueue(&[Change::Delete { ids: vec![home.id(key).to_string()] }]).expect("delete");
        let last = lock(&home.store.reader).query_row("SELECT max(id) FROM changes", [], |row| row.get(0));
        home.store.reject(last.expect("the deletion")).expect("reject");
        assert_eq!(home.shows(key), []);
        home.refuse();
        assert_eq!(home.shows(key), [Receipt]);
    }

    #[test]
    fn corrections_are_queued_in_parts_the_server_takes() {
        let home = Household::new();
        let keys: Vec<i64> = (0..5).map(|_| home.tell(showing(&[Receipt]))).collect();
        let denied = home.store.deny_content(&keys, Receipt, 2).expect("deny");
        home.store.undo_contents(denied, 3).expect("undo");
        let parts: Vec<usize> = home.queued().into_iter().map(|(photos, ..)| photos).collect();
        assert_eq!(parts, [2, 2, 1, 3, 2]);
        assert_eq!(home.in_all(Collection::Receipts).len(), 5);
    }

    #[test]
    fn only_a_photo_outside_the_trash_is_corrected() {
        let home = Household::new();
        let mut video = showing(&[Receipt]);
        video["kind"] = json!("video");
        let mut trashed = showing(&[Receipt]);
        trashed["trashedAt"] = json!("2026-12-21T10:00:00Z");
        let [video, trashed] = [video, trashed].map(|fields| home.tell(fields));
        assert_eq!(home.store.deny_content(&[video, trashed, 4711], Receipt, 1000).expect("deny"), Vec::<Said>::new());
        for key in [video, trashed, 4711] {
            assert_eq!(home.store.recognise(key, &[Document]).expect("recognise"), Vec::<Said>::new());
        }
        assert_eq!(home.queued(), []);
        assert_eq!(home.store.contents(video).expect("contents"), None);
        assert_eq!(home.shows(trashed), [Receipt]);
    }

    #[test]
    fn each_library_has_its_own() {
        let home = Household::new();
        let own = home.tell(showing(&[Receipt]));
        let shared = Uuid::now_v7();
        home.sync(&json!({ "assets": [home.told(shared, true, showing(&[Receipt]))] }));
        let shared = home.key(shared);
        home.store.deny_content(&[own], Receipt, 1000).expect("deny");
        let receipts = |filter| home.keys_in(Collection::Receipts, filter);
        assert_eq!((receipts(LibraryFilter::Personal), receipts(LibraryFilter::Shared)), (vec![], vec![shared]));
        home.store.deny_content(&[own, shared], Receipt, 1000).expect("deny");
        assert_eq!(home.queued(), [(1, Receipt, false), (1, Receipt, false)]);
        home.assert_agrees();
    }

    #[test]
    fn what_photos_show_is_not_said_as_long_as_no_server_told_it() {
        let home = Household::new();
        let tells = || home.store.collections(LibraryFilter::All, 0).expect("collections").tells_contents;
        let key = home.tell(json!({ "traits": { "selfie": true, "panorama": false, "screenshot": false } }));
        let knows = || home.store.knows_collections().expect("collections");
        assert_eq!((home.store.contents(key).expect("contents"), tells(), knows()), (None, false, Some(false)));
        home.tell(showing(&[]));
        assert_eq!((tells(), knows()), (true, Some(true)));
        assert_eq!(home.shows(key), [], "a server that tells it sends anew what it finds something in");
        home.sync(&json!({ "assets": [home.asset(home.id(key), false, home.anna)] }));
        assert_eq!((home.store.contents(key).expect("contents"), knows()), (None, None));
        assert_eq!(home.store.recognise(key, &[Receipt]).expect("recognise"), Vec::<Said>::new());

        home.store.clear().expect("clear");
        let key = home.tell(json!({ "traits": { "selfie": true } }));
        assert_eq!(home.store.contents(key).expect("contents"), None, "another server may be next");
    }

    #[test]
    fn knows_which_photo_has_a_code_to_ask_for() {
        let home = Household::new();
        let codes = [true, false].map(|has| home.tell(json!({ "traits": { "qrCode": has } })));
        assert_eq!(codes.map(|key| home.store.shows_code(key).expect("code")), [true, false]);
        assert!(!home.store.shows_code(4711).expect("code"));
    }
}
