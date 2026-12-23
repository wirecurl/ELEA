//! The people of an Elea account and their faces, as the sync brings them. Of an Immich account the store holds the
//! people alone, whose assets it knows as members of a collection.

use elea_protocol::{SyncFace, SyncPerson};
use rusqlite::{Transaction, params};

use super::{Store, insert_change, lock, visible};
use crate::changes::{Answered, Change, PeopleChange};
use crate::error::Result;
use crate::model::{Face, FacePerson, LibraryFilter, PersonSummary};

impl Store {
    /// The people of the libraries the filter lets through, with those hidden: favourites first, then those with a
    /// name, each in the order of an Immich server or by how many photos of the timeline show them, a stack once. Left
    /// out are those without a name and without such a photo, and the hidden ones of an Immich account.
    pub fn people(&self, filter: LibraryFilter) -> Result<Vec<PersonSummary>> {
        let connection = lock(&self.slow_reader);
        let mut statement = connection.prepare_cached(&format!(
            "SELECT p.id, p.name, p.is_favorite, p.is_hidden,
                IFNULL(p.library_id = (SELECT id FROM libraries WHERE kind = 'shared'), 0),
                IFNULL(c.photos, 0) AS photos,
                CASE WHEN p.library_id IS NULL THEN p.id ELSE IFNULL(
                    (SELECT f.id FROM faces f JOIN assets a ON a.id = f.asset_id AND a.is_trashed = 0
                     WHERE f.id = p.cover_face_id AND f.person_id = p.id),
                    (SELECT f.id FROM faces f JOIN assets a ON a.id = f.asset_id AND a.is_trashed = 0
                     WHERE f.person_id = p.id {LARGEST_FIRST} LIMIT 1)) END
             FROM people p LEFT JOIN (
                SELECT f.person_id AS person, COUNT(DISTINCT IFNULL(a.stack_id, a.id)) AS photos
                FROM faces f JOIN assets a ON a.id = f.asset_id
                WHERE f.person_id IS NOT NULL AND {visible} GROUP BY f.person_id) c ON c.person = p.id
             WHERE iif(p.library_id IS NULL, p.is_hidden = 0, p.name != '' OR c.photos > 0) {libraries}
             ORDER BY p.is_favorite DESC, p.name = '', p.position, photos DESC, p.id",
            visible = visible("a"),
            libraries = filter.clause().replace("a.", "p."),
        ))?;
        let rows = statement.query_map([], |row| {
            Ok(PersonSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                favorite: row.get(2)?,
                hidden: row.get(3)?,
                shared: row.get(4)?,
                count: row.get(5)?,
                cover: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The faces in an asset with who they are, from left to right.
    pub fn faces_in(&self, key: i64) -> Result<Vec<Face>> {
        let connection = lock(&self.reader);
        let mut statement = connection.prepare_cached(
            "SELECT f.id, p.id, p.name FROM assets a JOIN faces f ON f.asset_id = a.id
             LEFT JOIN people p ON p.id = f.person_id WHERE a.key = ?1 ORDER BY f.left, f.id",
        )?;
        let rows = statement.query_map([key], |row| {
            let person = match row.get(1)? {
                Some(id) => Some(FacePerson { id, name: row.get(2)? }),
                None => None,
            };
            Ok(Face { id: row.get(0)?, person })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The faces of a person outside the trash, the largest in their photo first.
    pub fn faces_of(&self, person: &str) -> Result<Vec<String>> {
        let connection = lock(&self.reader);
        let mut statement = connection.prepare_cached(&format!(
            "SELECT f.id FROM faces f JOIN assets a ON a.id = f.asset_id AND a.is_trashed = 0
             WHERE f.person_id = ?1 {LARGEST_FIRST}"
        ))?;
        let rows = statement.query_map([person], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Queues decisions about people like [`Store::enqueue`] and returns what undoes them, in order; nothing for those
    /// that change nothing or cannot be undone.
    pub fn enqueue_people(&self, changes: Vec<PeopleChange>) -> Result<Vec<PeopleChange>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let mut undo = Vec::new();
        for change in changes {
            let command = uuid::Uuid::now_v7();
            undo.extend(change.undo(&transaction, command)?);
            insert_change(&transaction, &Change::People(change), Some(command))?;
        }
        transaction.commit()?;
        undo.reverse();
        Ok(undo)
    }

    /// What the user decided that the server's suggestions may not reflect yet.
    pub fn answered(&self) -> Result<Answered> {
        let connection = lock(&self.reader);
        let mut statement = connection.prepare_cached(
            "SELECT change FROM changes c WHERE change ->> '$.kind' = 'people' AND NOT EXISTS (
                SELECT 1 FROM changes u
                WHERE u.change ->> '$.edit' = 'undo' AND u.change ->> '$.command' = c.command_id)",
        )?;
        let mut answered = Answered::default();
        for change in statement.query_map([], |row| row.get(0))? {
            if let Change::People(change) = change? {
                answered.note(change);
            }
        }
        Ok(answered)
    }
}

const LARGEST_FIRST: &str = "ORDER BY f.width * f.height DESC, f.id";

pub(super) fn put_person(transaction: &Transaction<'_>, person: &SyncPerson) -> rusqlite::Result<()> {
    transaction
        .prepare_cached(
            "INSERT INTO people (id, library_id, name, is_hidden, is_favorite, cover_face_id, server_name,
                server_is_hidden, server_cover_face_id)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET library_id = excluded.library_id, name = excluded.name,
                is_hidden = excluded.is_hidden, cover_face_id = excluded.cover_face_id,
                server_name = excluded.server_name, server_is_hidden = excluded.server_is_hidden,
                server_cover_face_id = excluded.server_cover_face_id, on_server = 1",
        )?
        .execute(params![
            person.id.to_string(),
            person.library_id.to_string(),
            person.name.as_deref().unwrap_or_default(),
            person.hidden,
            person.cover_face_id.map(|face| face.to_string()),
        ])?;
    Ok(())
}

pub(super) fn put_face(transaction: &Transaction<'_>, face: &SyncFace) -> rusqlite::Result<()> {
    transaction
        .prepare_cached(
            "INSERT INTO faces (id, asset_id, person_id, server_person_id, left, top, width, height)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET asset_id = excluded.asset_id, person_id = excluded.person_id,
                server_person_id = excluded.server_person_id, left = excluded.left, top = excluded.top,
                width = excluded.width, height = excluded.height",
        )?
        .execute(params![
            face.id.to_string(),
            face.asset_id.to_string(),
            face.person_id.map(|person| person.to_string()),
            face.left,
            face.top,
            face.width,
            face.height,
        ])?;
    Ok(())
}

/// Shows people as the server has them; the queued changes must be applied again after it.
pub(super) fn show_as_on_the_server(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction.execute_batch(
        "DELETE FROM people WHERE on_server = 0;
         UPDATE people SET name = server_name, is_hidden = server_is_hidden, cover_face_id = server_cover_face_id
         WHERE library_id IS NOT NULL AND (name != server_name OR is_hidden != server_is_hidden
            OR cover_face_id IS NOT server_cover_face_id);
         UPDATE faces SET person_id = server_person_id WHERE person_id IS NOT server_person_id;",
    )
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Command, FaceIds, FaceSelection};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::changes::{Faces, PeopleChange};
    use crate::model::{Face, FacePerson, LibraryFilter, PersonSummary, Scope};
    use crate::store::mirror::tests::Household;

    /// What a person is on the server; `name` is none until someone names them.
    fn person(id: Uuid, library: Uuid, name: Option<&str>, cover: Option<Uuid>) -> Value {
        json!({ "id": id, "libraryId": library, "name": name, "hidden": false, "coverFaceId": cover })
    }

    /// A face `size` of the photo wide and high; those `left` of others come first.
    fn face(id: Uuid, asset: Uuid, person: Option<Uuid>, left: f64, size: f64) -> Value {
        json!({ "id": id, "assetId": asset, "personId": person, "left": left, "top": 0.1, "width": size, "height": size })
    }

    impl Household {
        /// Syncs a photo of anna's that shows `people`, and returns it with its faces.
        fn photo_of(&self, shared: bool, people: &[Uuid]) -> (Uuid, Vec<Uuid>) {
            let (asset, _) = self.add(shared, self.anna);
            let ids: Vec<Uuid> = people.iter().map(|_| Uuid::now_v7()).collect();
            let faces: Vec<Value> =
                people.iter().zip(&ids).map(|(person, id)| face(*id, asset, Some(*person), 0.1, 0.2)).collect();
            self.sync(&json!({ "faces": faces }));
            (asset, ids)
        }

        fn people(&self, filter: LibraryFilter) -> Vec<PersonSummary> {
            self.store.people(filter).expect("people")
        }

        fn names(&self, filter: LibraryFilter) -> Vec<(String, u32)> {
            self.people(filter).into_iter().map(|person| (person.name, person.count)).collect()
        }

        /// The photos a person is shown on, and how many a stack stands for.
        fn photos_of(&self, person: Uuid) -> Vec<(i64, u32)> {
            let scope = Scope::Person(person.to_string());
            let [rows, ..] = [LibraryFilter::All, LibraryFilter::Personal, LibraryFilter::Shared]
                .map(|filter| self.store.timeline(&scope, filter, 0).expect("photos"));
            rows.iter().map(|row| (row.key, row.stack)).collect()
        }

        /// Who the faces in an asset are.
        fn who(&self, asset: Uuid) -> Vec<Option<String>> {
            let faces = self.store.faces_in(self.key(asset)).expect("faces");
            faces.into_iter().map(|face| face.person.map(|person| person.name)).collect()
        }
    }

    #[test]
    fn those_with_a_name_come_first_and_then_those_in_more_photos() {
        let home = Household::new();
        let [ada, bea, often, once, never, family] = std::array::from_fn(|_| Uuid::now_v7());
        home.sync(&json!({ "people": [
            person(ada, home.personal, Some("Ada"), None), person(bea, home.personal, Some("Bea"), None),
            person(often, home.personal, None, None), person(once, home.personal, None, None),
            person(never, home.personal, None, None), person(family, home.shared, Some("Cleo"), None),
        ] }));
        home.photo_of(false, &[often, once, bea]);
        home.photo_of(false, &[often]);
        home.photo_of(true, &[family]);
        home.photo_of(true, &[family]);

        let people = home.people(LibraryFilter::All);
        let ids: Vec<&str> = people.iter().map(|person| person.id.as_str()).collect();
        let expected = [family, bea, ada, often, once].map(|id| id.to_string());
        assert_eq!(ids, expected, "without the one nobody named and no photo shows");
        assert_eq!(people.iter().map(|person| person.count).collect::<Vec<_>>(), [2, 1, 0, 2, 1]);
        assert_eq!(people.iter().map(|person| person.shared).collect::<Vec<_>>(), [true, false, false, false, false]);

        assert_eq!(home.names(LibraryFilter::Shared), [("Cleo".to_owned(), 2)]);
        assert_eq!(home.people(LibraryFilter::Personal).len(), 4);
    }

    #[test]
    fn a_person_counts_what_their_photos_show() {
        let home = Household::new();
        let ada = Uuid::now_v7();
        home.sync(&json!({ "people": [person(ada, home.personal, Some("Ada"), None)] }));
        let [first, second, single, archived, trashed] = std::array::from_fn(|_| home.photo_of(false, &[ada, ada]).0);
        let stack = Uuid::now_v7();
        let with = |id: Uuid, field: &str, value: Value| {
            let mut asset = home.asset(id, false, home.anna);
            asset[field] = value;
            asset
        };
        home.sync(&json!({
            "stacks": [home.stack(stack, false, second)],
            "assets": [
                with(first, "stackId", json!(stack)), with(second, "stackId", json!(stack)),
                with(archived, "archived", json!(true)), with(trashed, "trashedAt", json!("2026-12-21T10:00:00Z")),
            ],
        }));

        assert_eq!(home.names(LibraryFilter::All), [("Ada".to_owned(), 2)], "two faces in a photo are one photo");
        let mut shown = home.photos_of(ada);
        shown.sort_unstable();
        assert_eq!(shown, [(home.key(second), 2), (home.key(single), 0)]);
    }

    #[test]
    fn a_stack_of_a_person_holds_the_photos_that_show_them() {
        let home = Household::new();
        let ada = Uuid::now_v7();
        home.sync(&json!({ "people": [person(ada, home.personal, Some("Ada"), None)] }));
        let ((with_her, _), (without, _)) = (home.photo_of(false, &[ada]), home.photo_of(false, &[]));
        let stack = Uuid::now_v7();
        let assets = [with_her, without].map(|id| {
            let mut asset = home.asset(id, false, home.anna);
            asset["stackId"] = json!(stack);
            asset
        });
        home.sync(&json!({ "stacks": [home.stack(stack, false, without)], "assets": assets }));
        assert_eq!(home.photos_of(ada), [(home.key(with_her), 0)]);
    }

    #[test]
    fn the_cover_is_a_face_that_still_shows_the_person() {
        let home = Household::new();
        let ada = Uuid::now_v7();
        let ((first, _), (second, _)) = (home.photo_of(false, &[]), home.photo_of(false, &[]));
        let [chosen, small, large] = std::array::from_fn(|_| Uuid::now_v7());
        home.sync(&json!({
            "people": [person(ada, home.personal, Some("Ada"), Some(chosen))],
            "faces": [
                face(chosen, first, Some(ada), 0.1, 0.1), face(small, second, Some(ada), 0.1, 0.2),
                face(large, second, Some(ada), 0.5, 0.3),
            ],
        }));
        let cover = || home.people(LibraryFilter::All)[0].cover.clone();
        assert_eq!(cover(), Some(chosen.to_string()));

        let trashed = |id: Uuid| {
            let mut asset = home.asset(id, false, home.anna);
            asset["trashedAt"] = json!("2026-12-21T10:00:00Z");
            asset
        };
        home.sync(&json!({ "assets": [trashed(first)] }));
        assert_eq!(cover(), Some(large.to_string()), "the largest of the others while it is in the trash");

        home.sync(&json!({ "assets": [home.asset(first, false, home.anna)] }));
        assert_eq!(cover(), Some(chosen.to_string()));
        home.sync(&json!({ "faces": [face(chosen, first, None, 0.1, 0.1)] }));
        assert_eq!(cover(), Some(large.to_string()), "it is someone else's now");

        home.sync(&json!({ "assets": [trashed(first), trashed(second)] }));
        assert_eq!(cover(), None);
    }

    #[test]
    fn the_faces_in_a_photo_go_from_left_to_right() {
        let home = Household::new();
        let ada = Uuid::now_v7();
        let (photo, _) = home.photo_of(false, &[]);
        let [right, left] = [Uuid::now_v7(), Uuid::now_v7()];
        let mut hidden = person(ada, home.personal, Some("Ada"), None);
        hidden["hidden"] = json!(true);
        home.sync(&json!({
            "people": [hidden],
            "faces": [face(right, photo, None, 0.6, 0.1), face(left, photo, Some(ada), 0.2, 0.1)],
        }));
        let ada = FacePerson { id: ada.to_string(), name: "Ada".to_owned() };
        assert_eq!(
            home.store.faces_in(home.key(photo)).expect("faces"),
            [Face { id: left.to_string(), person: Some(ada) }, Face { id: right.to_string(), person: None }]
        );
        assert_eq!(home.store.faces_in(4711).expect("faces"), []);
    }

    #[test]
    fn what_is_gone_on_the_server_goes_here() {
        let home = Household::new();
        let [ada, bea] = [Uuid::now_v7(), Uuid::now_v7()];
        home.sync(&json!({ "people": [
            person(ada, home.personal, Some("Ada"), None), person(bea, home.personal, Some("Bea"), None),
        ] }));
        let (photo, faces) = home.photo_of(false, &[ada, bea]);
        let (gone, _) = home.photo_of(false, &[bea]);
        assert_eq!(home.who(photo).len(), 2);

        home.sync(&json!({ "tombstones": [{ "kind": "face", "id": faces[0] }] }));
        assert_eq!(home.who(photo), [Some("Bea".to_owned())]);

        // Merged into another elsewhere: the faces come with the one that stays.
        home.sync(&json!({
            "tombstones": [{ "kind": "person", "id": bea }],
            "faces": [face(faces[1], photo, Some(ada), 0.1, 0.2)],
        }));
        assert_eq!(home.names(LibraryFilter::All), [("Ada".to_owned(), 1)]);
        assert_eq!(home.who(gone), [None], "until the page with the face comes");

        home.sync(&json!({ "tombstones": [{ "kind": "asset", "id": photo }] }));
        assert_eq!(home.names(LibraryFilter::All), [("Ada".to_owned(), 0)]);
    }

    #[test]
    fn an_asset_that_only_moved_keeps_the_faces_a_page_before_brought() {
        let home = Household::new();
        let ada = Uuid::now_v7();
        home.sync(&json!({ "people": [person(ada, home.personal, Some("Ada"), None)] }));
        let (photo, faces) = home.photo_of(false, &[ada]);

        let epoch = home.store.begin_refresh();
        home.sync_since(
            epoch,
            &json!({
                "tombstones": [{ "kind": "asset", "id": photo }],
                "faces": [face(faces[0], photo, None, 0.1, 0.2)], "hasMore": true,
            }),
        );
        home.sync_since(epoch, &json!({ "assets": [home.asset(photo, true, home.anna)] }));
        assert_eq!(home.who(photo), [None], "nobody of the other library");
    }

    #[test]
    fn a_library_takes_its_people_and_faces_along() {
        let home = Household::new();
        let [ada, family] = [Uuid::now_v7(), Uuid::now_v7()];
        home.sync(&json!({ "people": [
            person(ada, home.personal, Some("Ada"), None), person(family, home.shared, Some("Cleo"), None),
        ] }));
        let ((mine, _), (shared, _)) = (home.photo_of(false, &[ada]), home.photo_of(true, &[family]));

        // Found again by another model, all at once.
        home.sync(&json!({ "tombstones": [{ "kind": "libraryFaces", "id": home.personal }] }));
        assert_eq!((home.who(mine), home.who(shared)), (vec![], vec![Some("Cleo".to_owned())]));

        home.sync(&json!({ "tombstones": [{ "kind": "library", "id": home.shared }] }));
        assert_eq!(home.names(LibraryFilter::All), [("Ada".to_owned(), 0)]);
        // The user brought it along, with its faces before the photo.
        home.sync(&json!({ "assets": [home.asset(shared, false, home.anna)] }));
        assert_eq!(home.who(shared), Vec::<Option<String>>::new());
    }

    #[test]
    fn a_sync_from_the_start_leaves_out_who_it_did_not_bring() {
        let home = Household::new();
        let [ada, bea] = [Uuid::now_v7(), Uuid::now_v7()];
        let people = [ada, bea].map(|id| person(id, home.personal, Some("Ada"), None));
        home.sync(&json!({ "people": people }));
        let (photo, faces) = home.photo_of(false, &[ada, bea]);

        home.store.begin_resync().expect("resync");
        home.sync(&json!({
            "assets": [home.asset(photo, false, home.anna)], "people": [people[1]],
            "faces": [face(faces[1], photo, Some(bea), 0.1, 0.2)],
        }));
        assert_eq!(home.people(LibraryFilter::All)[0].id, bea.to_string());
        assert_eq!((home.people(LibraryFilter::All).len(), home.who(photo).len()), (1, 1));
    }

    #[test]
    fn nobody_of_the_account_before_stays() {
        let home = Household::new();
        let ada = Uuid::now_v7();
        home.sync(&json!({ "people": [person(ada, home.personal, Some("Ada"), None)] }));
        let (photo, _) = home.photo_of(false, &[ada]);
        home.store.clear().expect("clear");
        assert_eq!(home.people(LibraryFilter::All), []);
        home.sync(&json!({ "assets": [home.asset(photo, false, home.anna)] }));
        assert_eq!(home.who(photo), Vec::<Option<String>>::new());
    }

    /// Ada and Bea with two photos each, and somebody without a name in one.
    struct Known {
        home: Household,
        ada: Uuid,
        bea: Uuid,
        unnamed: Uuid,
        /// Ada's two, Bea's two and the one of who has no name.
        photos: [(Uuid, Uuid); 5],
    }

    impl Known {
        fn new() -> Self {
            let home = Household::new();
            let [ada, bea, unnamed] = std::array::from_fn(|_| Uuid::now_v7());
            home.sync(&json!({ "people": [
                person(ada, home.personal, Some("Ada"), None), person(bea, home.personal, Some("Bea"), None),
                person(unnamed, home.personal, None, None),
            ] }));
            let photos = [ada, ada, bea, bea, unnamed].map(|person| {
                let (photo, faces) = home.photo_of(false, &[person]);
                (photo, faces[0])
            });
            Self { home, ada, bea, unnamed, photos }
        }

        /// Queues a change and returns what undoes it.
        fn decide(&self, change: PeopleChange) -> Vec<PeopleChange> {
            self.home.store.enqueue_people(vec![change]).expect("queue")
        }

        fn names(&self) -> Vec<(String, u32)> {
            self.home.names(LibraryFilter::All)
        }

        fn server_people(&self) -> Value {
            json!([
                person(self.ada, self.home.personal, Some("Ada"), None),
                person(self.bea, self.home.personal, Some("Bea"), None),
                person(self.unnamed, self.home.personal, None, None),
            ])
        }
    }

    fn named(people: &[(&str, u32)]) -> Vec<(String, u32)> {
        people.iter().map(|&(name, count)| (name.to_owned(), count)).collect()
    }

    fn ids(faces: &[Uuid]) -> Faces {
        Faces::Ids { faces: faces.iter().map(Uuid::to_string).collect() }
    }

    #[test]
    fn a_refused_decision_about_a_person_shows_what_another_device_did_meanwhile() {
        let known = Known::new();
        let ada = known.ada.to_string();
        let faces = known.home.store.faces_of(&ada).expect("faces");
        known.decide(PeopleChange::Rename { person: ada.clone(), name: " Adele ".to_owned() });
        known.decide(PeopleChange::Hide { person: ada.clone(), hidden: true });
        known.decide(PeopleChange::Cover { person: ada.clone(), face: faces[1].clone() });
        let shown = || {
            let people = known.home.people(LibraryFilter::All);
            people.into_iter().find(|person| person.id == ada).expect("ada")
        };
        let (now, before) = (shown(), &faces[0]);
        assert_eq!((now.name.as_str(), now.hidden, now.cover.as_ref()), ("Adele", true, Some(&faces[1])));

        // Another device renames her too; what waits stays on top.
        known.home.sync(&json!({ "people": [person(known.ada, known.home.personal, Some("Ada L."), None)] }));
        assert_eq!((shown().name.as_str(), shown().hidden), ("Adele", true));
        known.home.refuse();
        assert_eq!((shown().name.as_str(), shown().hidden), ("Ada L.", true), "the others still wait");
        known.home.refuse();
        known.home.refuse();
        assert_eq!((shown().hidden, shown().cover.as_ref()), (false, Some(before)));
    }

    #[test]
    fn one_person_takes_over_the_faces_and_the_name_of_another() {
        let known = Known::new();
        known.decide(PeopleChange::Merge { person: known.unnamed.to_string(), others: vec![known.bea.to_string()] });
        assert_eq!(known.names(), named(&[("Bea", 3), ("Ada", 2)]));
        assert_eq!(known.home.people(LibraryFilter::All)[0].id, known.unnamed.to_string());

        // A sync that began before the server had it does not take it back.
        let epoch = known.home.store.begin_refresh();
        known.home.send();
        known.home.sync_since(epoch, &json!({ "people": known.server_people() }));
        assert_eq!(known.names(), named(&[("Bea", 3), ("Ada", 2)]));

        let faces: Vec<Value> =
            known.photos[2..4].iter().map(|&(photo, id)| face(id, photo, Some(known.unnamed), 0.1, 0.2)).collect();
        known.home.sync(&json!({
            "tombstones": [{ "kind": "person", "id": known.bea }],
            "people": [person(known.unnamed, known.home.personal, Some("Bea"), None)], "faces": faces,
        }));
        assert_eq!(known.names(), named(&[("Bea", 3), ("Ada", 2)]), "as the server has it now");
    }

    #[test]
    fn what_names_a_person_who_is_gone_changes_nothing() {
        let known = Known::new();
        // Merged into Ada elsewhere, before this change reaches the server.
        known.decide(PeopleChange::Assign { person: known.bea.to_string(), faces: ids(&[known.photos[4].1]) });
        assert_eq!(known.names(), named(&[("Bea", 3), ("Ada", 2)]));
        let faces: Vec<Value> =
            known.photos[2..4].iter().map(|&(photo, id)| face(id, photo, Some(known.ada), 0.1, 0.2)).collect();
        known.home.sync(&json!({ "tombstones": [{ "kind": "person", "id": known.bea }], "faces": faces }));
        assert_eq!(known.names(), named(&[("Ada", 4), ("", 1)]));
        known.decide(PeopleChange::Merge { person: known.bea.to_string(), others: vec![known.ada.to_string()] });
        assert_eq!(known.names(), named(&[("Ada", 4), ("", 1)]));
        known.home.refuse();
        known.home.refuse();
        assert_eq!(known.names(), named(&[("Ada", 4), ("", 1)]));
    }

    #[test]
    fn a_new_person_can_be_named_before_the_server_knows_them() {
        let known = Known::new();
        let new = Uuid::now_v7().to_string();
        known.decide(PeopleChange::Create {
            person: new.clone(),
            faces: ids(&[known.photos[0].1]),
            name: "Cleo".to_owned(),
        });
        known.decide(PeopleChange::Rename { person: new.clone(), name: "Clea".to_owned() });
        assert_eq!(known.names(), named(&[("Bea", 2), ("Ada", 1), ("Clea", 1), ("", 1)]));

        known.home.sync(&json!({ "people": known.server_people() }));
        assert_eq!(known.names()[2], ("Clea".to_owned(), 1), "still queued");
        known.home.refuse();
        assert_eq!(known.names(), named(&[("Ada", 2), ("Bea", 2), ("", 1)]));
        known.home.refuse();
        assert_eq!(known.home.store.pending_changes().expect("pending"), 0);
    }

    #[test]
    fn photos_given_to_someone_take_the_rest_of_their_stacks_along() {
        let known = Known::new();
        let (home, stack) = (&known.home, Uuid::now_v7());
        let assets = [known.photos[0].0, known.photos[1].0, known.photos[2].0].map(|id| {
            let mut asset = home.asset(id, false, home.anna);
            asset["stackId"] = json!(stack);
            asset
        });
        home.sync(&json!({ "stacks": [home.stack(stack, false, known.photos[0].0)], "assets": assets }));
        let first = |of: Uuid| Faces::Photos { of: of.to_string(), assets: vec![known.photos[0].0.to_string()] };

        known.decide(PeopleChange::Reject { person: known.ada.to_string(), faces: first(known.ada) });
        assert_eq!(
            known.photos.map(|(photo, _)| home.who(photo)[0].clone())[..3],
            [None, None, Some("Bea".to_owned())]
        );
        known.home.refuse();

        known.decide(PeopleChange::Assign { person: known.bea.to_string(), faces: first(known.ada) });
        assert_eq!(known.names(), named(&[("Bea", 2), ("Ada", 0), ("", 1)]), "the stack and the other photo of Bea");
    }

    #[test]
    fn an_undo_shows_everything_as_it_was() {
        let known = Known::new();
        let (ada, bea, unnamed) = (known.ada.to_string(), known.bea.to_string(), known.unnamed.to_string());
        let before = known.names();
        let decisions = [
            PeopleChange::Merge { person: ada.clone(), others: vec![bea.clone(), unnamed.clone()] },
            PeopleChange::Merge { person: unnamed, others: vec![bea.clone()] },
            PeopleChange::Assign { person: bea.clone(), faces: ids(&[known.photos[0].1, known.photos[4].1]) },
            PeopleChange::Reject { person: bea.clone(), faces: ids(&[known.photos[2].1, known.photos[3].1]) },
            PeopleChange::Create {
                person: Uuid::now_v7().to_string(),
                faces: ids(&[known.photos[0].1, known.photos[1].1]),
                name: "Cleo".to_owned(),
            },
            PeopleChange::KeepApart { person: ada, other: bea },
        ];
        for change in decisions {
            let undo = known.decide(change.clone());
            assert_eq!(undo.len(), 1);
            known.home.store.enqueue_people(undo).expect("undo");
            assert_eq!(known.names(), before, "{change:?}");

            // The server has the change, and only then the undo: what it sends in between ends the people for good.
            known.home.send();
            known.home.sync(&json!({}));
            assert_eq!(known.names(), before, "{change:?}");
            known.home.send();
            known.home.sync(&json!({}));
            assert_eq!(known.home.store.pending_changes().expect("pending"), 0);
        }
    }

    #[test]
    fn the_opposite_undoes_a_name_and_hiding() {
        let known = Known::new();
        let ada = known.ada.to_string();
        let rename = |name: &str| PeopleChange::Rename { person: ada.clone(), name: name.to_owned() };
        let hide = |hidden| PeopleChange::Hide { person: ada.clone(), hidden };
        assert_eq!(known.decide(rename(" Adele ")), [rename("Ada")]);
        assert_eq!(known.decide(rename("Adele")), [], "nothing changed");
        assert_eq!(known.decide(rename("")), [rename("Adele")]);
        assert_eq!(known.decide(rename("Ada")), [rename("")]);
        assert_eq!(known.decide(hide(false)), []);
        assert_eq!(known.decide(hide(true)), [hide(false)]);

        let gone = Uuid::now_v7().to_string();
        assert_eq!(known.decide(PeopleChange::Rename { person: gone.clone(), name: "Cleo".to_owned() }), []);
        assert_eq!(known.decide(PeopleChange::Hide { person: gone, hidden: true }), []);
        let face = known.photos[1].1.to_string();
        assert_eq!(known.decide(PeopleChange::Cover { person: ada.clone(), face }), []);
    }

    #[test]
    fn an_undo_brings_back_who_the_server_removed() {
        let known = Known::new();
        let before = known.names();
        let undo =
            known.decide(PeopleChange::Merge { person: known.ada.to_string(), others: vec![known.bea.to_string()] });
        known.home.send();
        let faces: Vec<Value> =
            known.photos[2..4].iter().map(|&(photo, id)| face(id, photo, Some(known.ada), 0.1, 0.2)).collect();
        known.home.sync(&json!({ "tombstones": [{ "kind": "person", "id": known.bea }], "faces": faces }));
        assert_eq!(known.names(), named(&[("Ada", 4), ("", 1)]));

        // Meanwhile another device gave one of the faces to the one without a name.
        known.home.sync(&json!({
            "faces": [face(known.photos[3].1, known.photos[3].0, Some(known.unnamed), 0.1, 0.2)],
        }));
        known.home.store.enqueue_people(undo).expect("undo");
        assert_eq!(known.names(), named(&[("Ada", 2), ("Bea", 1), ("", 2)]), "that one stays there");
        known.home.refuse();
        assert_ne!(known.names(), before);
        assert_eq!(known.names(), named(&[("Ada", 3), ("", 2)]), "as the server has it");
    }

    #[test]
    fn a_refused_decision_takes_its_undo_along() {
        let known = Known::new();
        let before = known.names();
        let undo =
            known.decide(PeopleChange::Merge { person: known.ada.to_string(), others: vec![known.bea.to_string()] });
        known.home.store.enqueue_people(undo).expect("undo");
        known.decide(PeopleChange::Rename { person: known.ada.to_string(), name: "Adele".to_owned() });
        known.home.refuse();
        assert_eq!(known.home.store.pending_changes().expect("pending"), 1, "the other change stays");
        known.home.refuse();
        assert_eq!(known.names(), before);
    }

    #[test]
    fn a_photo_leaves_its_people_behind_and_finds_them_again() {
        let known = Known::new();
        let (photo, id) = known.photos[0];
        let key = known.home.key(photo);
        known.home.move_to(true, &[key]).expect("move");
        assert_eq!(known.home.who(photo), [None]);
        assert_eq!(known.names()[1], ("Ada".to_owned(), 1));
        known.home.move_to(false, &[key]).expect("back");
        assert_eq!(known.home.who(photo), [Some("Ada".to_owned())]);

        // Someone else in the other library: the server knows better than what waits.
        known.home.refuse();
        known.home.refuse();
        let family = Uuid::now_v7();
        known.home.sync(&json!({
            "people": [person(family, known.home.shared, Some("Cleo"), None)],
            "assets": [known.home.asset(photo, true, known.home.anna)],
            "faces": [face(id, photo, Some(family), 0.1, 0.2)],
        }));
        assert_eq!(known.home.who(photo), [Some("Cleo".to_owned())]);
    }

    #[test]
    fn decisions_go_out_in_parts_the_server_takes() {
        let known = Known::new();
        let new = Uuid::now_v7();
        let create = PeopleChange::Create {
            person: new.to_string(),
            faces: ids(&known.photos.map(|(_, face)| face)),
            name: " Cleo ".to_owned(),
        };
        let parts = create.split(2);
        let commands: Vec<Command> = parts.iter().map(|part| part.command().expect("a command")).collect();
        let of = |command: &Command| match command {
            Command::CreatePerson(create) => (create.person_id, create.name.clone(), create.faces.clone()),
            Command::AssignFaces(assign) => (assign.person_id, None, assign.faces.clone()),
            other => panic!("{other:?}"),
        };
        let faces = |range: std::ops::Range<usize>| {
            FaceSelection::Ids(FaceIds { face_ids: known.photos[range].iter().map(|(_, face)| *face).collect() })
        };
        assert_eq!(
            commands.iter().map(of).collect::<Vec<_>>(),
            [(new, Some("Cleo".to_owned()), faces(0..2)), (new, None, faces(2..4)), (new, None, faces(4..5))]
        );

        let undo = known.home.store.enqueue_people(parts).expect("queue");
        assert_eq!(undo.len(), 3);
        known.home.store.enqueue_people(undo).expect("undo");
        assert_eq!(known.names(), named(&[("Ada", 2), ("Bea", 2), ("", 1)]));

        let many = |count: usize| (0..count).map(|_| Uuid::now_v7().to_string()).collect();
        assert_eq!(PeopleChange::Merge { person: new.to_string(), others: many(101) }.split(1000).len(), 2);
        assert_eq!(PeopleChange::Rename { person: "of Immich".to_owned(), name: String::new() }.command(), None);
    }

    #[test]
    fn a_question_is_answered_until_the_answer_is_undone() {
        let known = Known::new();
        let (ada, bea) = (known.ada.to_string(), known.bea.to_string());
        let (first, second) = (known.photos[2].1, known.photos[4].1);
        let answered = || known.home.store.answered().expect("answers");
        let undo = known.decide(PeopleChange::Reject { person: ada.clone(), faces: ids(&[first]) });
        assert!(answered().has_face(&ada, &first.to_string()));
        assert!(!answered().has_face(&bea, &first.to_string()), "she may still be Bea");
        assert!(!answered().has_face(&ada, &second.to_string()));
        known.home.send();
        assert!(answered().has_face(&ada, &first.to_string()), "until a sync shows that the server has it");
        known.home.store.enqueue_people(undo).expect("undo");
        assert!(!answered().has_face(&ada, &first.to_string()));

        known.decide(PeopleChange::Assign { person: bea.clone(), faces: ids(&[second]) });
        assert!(answered().has_face(&ada, &second.to_string()));
        assert!(!answered().has_pair(&ada, &bea));
        known.decide(PeopleChange::KeepApart { person: bea.clone(), other: ada.clone() });
        assert!(answered().has_pair(&ada, &bea) && answered().has_pair(&bea, &ada));
        known.decide(PeopleChange::Merge { person: ada.clone(), others: vec![known.unnamed.to_string()] });
        assert!(answered().has_pair(&known.unnamed.to_string(), &bea), "there is no such person any more");
    }
}
