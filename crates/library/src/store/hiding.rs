//! Hiding photos and videos from their user, whose store then holds nothing of them.

use uuid::Uuid;

use super::{Store, insert_change, lock};
use crate::changes::Change;
use crate::error::Result;

impl Store {
    /// Hides the assets with these keys, with the rest of their stacks as the server does it, and queues that in parts
    /// of at most `most`. Returns the ids the parts are sent under, by which they can be taken back.
    pub fn enqueue_hiding(&self, keys: &[i64], most: usize) -> Result<Vec<Uuid>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let ids: Vec<String> = transaction
            .prepare_cached(
                "WITH named AS (SELECT a.id, a.stack_id FROM json_each(?1) k JOIN assets a ON a.key = k.value)
                 SELECT id FROM named
                 UNION SELECT id FROM assets WHERE stack_id IN (SELECT stack_id FROM named)",
            )?
            .query_map([serde_json::Value::from(keys).to_string()], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut commands = Vec::new();
        for part in ids.chunks(most) {
            let command = Uuid::now_v7();
            insert_change(&transaction, &Change::Hide { ids: part.to_vec() }, Some(command))?;
            commands.push(command);
        }
        transaction.commit()?;
        Ok(commands)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::mirror::tests::Household;
    use super::*;
    use crate::model::{LibraryFilter, Scope};

    fn shown(home: &Household) -> Vec<i64> {
        let mut rows = home.store.timeline(&Scope::Library, LibraryFilter::All, 0).expect("timeline");
        rows.extend(home.store.timeline(&Scope::Trash, LibraryFilter::All, 0).expect("trash"));
        let mut keys: Vec<i64> = rows.iter().map(|row| row.key).collect();
        keys.sort_unstable();
        keys
    }

    fn hide(home: &Household, keys: &[i64]) -> Vec<Change> {
        let commands = home.store.enqueue_hiding(keys, 1000).expect("hide");
        commands.into_iter().map(|command| Change::UndoHiding { command }).collect()
    }

    fn undo(home: &Household, undo: &[Change]) {
        home.store.enqueue(undo).expect("undo");
    }

    /// What the sync tells of an asset the user hides.
    fn gone(home: &Household, key: i64) -> serde_json::Value {
        json!({ "tombstones": [{ "kind": "asset", "id": home.id(key) }] })
    }

    #[test]
    fn a_stack_is_hidden_as_a_whole() {
        let home = Household::new();
        let (_, other) = home.add(false, home.anna);
        let [stack, first, second] = std::array::from_fn(|_| Uuid::now_v7());
        let of_stack = [first, second].map(|id| {
            let mut asset = home.asset(id, false, home.anna);
            asset["stackId"] = json!(stack);
            asset
        });
        home.sync(&json!({ "stacks": [home.stack(stack, false, first)], "assets": of_stack }));

        hide(&home, &[home.key(second)]);

        assert_eq!(shown(&home), [other]);
        let (_, change) = home.store.next_change().expect("next").expect("queued");
        let Change::Hide { mut ids } = change else { panic!("{change:?}") };
        ids.sort_unstable();
        assert_eq!(ids, [first.to_string(), second.to_string()]);
    }

    #[test]
    fn it_is_queued_in_parts_and_nothing_for_what_is_not_there() {
        let home = Household::new();
        let keys: Vec<i64> = (0..3).map(|_| home.add(false, home.anna).1).collect();
        assert_eq!(home.store.enqueue_hiding(&keys, 2).expect("hide").len(), 2);
        assert_eq!(home.store.enqueue_hiding(&keys, 2).expect("hide"), Vec::<Uuid>::new());
        assert_eq!(home.store.pending_changes().expect("pending"), 2);
    }

    #[test]
    fn taking_it_back_shows_them_again_at_once_whether_or_not_the_server_has_it() {
        for is_sent in [false, true] {
            let home = Household::new();
            let (_, key) = home.add(false, home.anna);
            let back = hide(&home, &[key]);
            if is_sent {
                home.send();
            }
            assert_eq!(shown(&home), Vec::<i64>::new());
            undo(&home, &back);
            assert_eq!(shown(&home), [key]);
            home.sync(&json!({}));
            assert_eq!(shown(&home), [key], "after a sync that says nothing of it");
        }
    }

    #[test]
    fn taken_back_after_a_sync_it_comes_with_the_next_one() {
        let home = Household::new();
        let (id, key) = home.add(false, home.anna);
        let tombstone = gone(&home, key);
        let back = hide(&home, &[key]);
        home.send();
        home.sync(&tombstone);
        undo(&home, &back);
        assert_eq!(shown(&home), Vec::<i64>::new());
        home.send();
        home.sync(&json!({ "assets": [home.asset(id, false, home.anna)] }));
        assert_eq!(shown(&home), [home.key(id)]);
        assert_eq!(home.store.pending_changes().expect("pending"), 0);
    }

    #[test]
    fn it_stays_hidden_when_the_server_refuses_to_take_it_back() {
        let home = Household::new();
        let (_, key) = home.add(false, home.anna);
        let back = hide(&home, &[key]);
        home.send();
        undo(&home, &back);
        home.refuse();
        assert_eq!(shown(&home), Vec::<i64>::new());
    }

    #[test]
    fn a_refused_hiding_brings_them_back_and_leaves_nothing_to_take_back() {
        let home = Household::new();
        let (_, key) = home.add(false, home.anna);
        let back = hide(&home, &[key]);
        undo(&home, &back);
        home.refuse();
        assert_eq!(shown(&home), [key]);
        assert_eq!(home.store.pending_changes().expect("pending"), 0);
    }

    #[test]
    fn what_was_deleted_meanwhile_does_not_come_back() {
        let home = Household::new();
        let ((_, deleted), (_, kept)) = (home.add(false, home.anna), home.add(false, home.anna));
        let tombstone = gone(&home, deleted);
        hide(&home, &[deleted, kept]);
        home.sync(&tombstone);
        home.refuse();
        assert_eq!(shown(&home), [kept]);
    }
}
