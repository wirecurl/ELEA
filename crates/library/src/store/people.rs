//! The people of an Elea account and their faces, as the sync brings them. Of an Immich account the store holds the
//! people alone, whose assets it knows as members of a collection.

use elea_protocol::{SyncFace, SyncPerson};
use rusqlite::{Transaction, params};

use super::{Store, lock, visible};
use crate::error::Result;
use crate::model::{Face, FacePerson, LibraryFilter, PersonSummary};

impl Store {
    /// The people of the libraries the filter lets through, with those hidden: favourites first, then those with a
    /// name, each in the order of an Immich server or by how many photos of the timeline show them, a stack once. Left
    /// out are those without a name and without such a photo, and the hidden ones of an Immich account.
    pub fn people(&self, filter: LibraryFilter) -> Result<Vec<PersonSummary>> {
        let connection = lock(&self.reader);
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
            "SELECT f.id, p.id, p.name, p.is_hidden FROM assets a JOIN faces f ON f.asset_id = a.id
             LEFT JOIN people p ON p.id = f.person_id WHERE a.key = ?1 ORDER BY f.left, f.id",
        )?;
        let rows = statement.query_map([key], |row| {
            let person = match row.get(1)? {
                Some(id) => Some(FacePerson { id, name: row.get(2)?, hidden: row.get(3)? }),
                None => None,
            };
            Ok(Face { id: row.get(0)?, person })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
    use serde_json::{Value, json};
    use uuid::Uuid;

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
        let ada = FacePerson { id: ada.to_string(), name: "Ada".to_owned(), hidden: true };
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
}
