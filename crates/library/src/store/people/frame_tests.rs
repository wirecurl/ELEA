//! Frames users draw, move and dismiss, before the server has them, while it does and after it refused them.

use elea_protocol::{Command, FacePlace};
use serde_json::{Value, json};
use uuid::Uuid;

use super::tests::{face, person};
use crate::changes::{Faces, PeopleChange};
use crate::error::Error;
use crate::model::{Face, LibraryFilter};
use crate::store::lock;
use crate::store::mirror::tests::Household;

const PLACE: FacePlace = FacePlace { left: 0.6, top: 0.1, width: 0.2, height: 0.3 };
const OTHER: FacePlace = FacePlace { left: 0.4, top: 0.5, width: 0.1, height: 0.1 };
/// Where [`Household::photo_of`] puts a face.
const FOUND: FacePlace = FacePlace { left: 0.1, top: 0.1, width: 0.2, height: 0.2 };

/// A photo of Ada, whose face the server found.
struct Photo {
    home: Household,
    ada: Uuid,
    id: Uuid,
    face: Uuid,
}

impl Photo {
    fn new() -> Self {
        let home = Household::new();
        let ada = Uuid::now_v7();
        home.sync(&json!({ "people": [person(ada, home.personal, Some("Ada"), None)] }));
        let (photo, faces) = home.photo_of(false, &[ada]);
        Self { home, ada, id: photo, face: faces[0] }
    }

    fn decide(&self, changes: Vec<PeopleChange>) -> Vec<PeopleChange> {
        self.home.store.enqueue_people(changes).expect("queue")
    }

    fn undo(&self, undo: Vec<PeopleChange>) {
        assert_eq!(self.decide(undo), [], "an undo has none");
    }

    /// Draws a frame and says it is a new person's; returns the face.
    fn draw(&self, name: &str) -> (Uuid, Vec<PeopleChange>) {
        let face = Uuid::now_v7();
        let add = self.adding(face, PLACE, None);
        let faces = Faces::Ids { faces: vec![face.to_string()] };
        let create = PeopleChange::Create { person: Uuid::now_v7().to_string(), faces, name: name.to_owned() };
        (face, self.decide(vec![add, create]))
    }

    fn adding(&self, face: Uuid, place: FacePlace, geometry: Option<Uuid>) -> PeopleChange {
        let (face, asset) = (face.to_string(), self.id.to_string());
        PeopleChange::AddFace { face, asset, place, geometry: geometry.map(|id| id.to_string()) }
    }

    fn faces(&self) -> Vec<Face> {
        self.home.store.faces_in(self.home.key(self.id)).expect("faces").faces
    }

    /// The faces as the interface shows them: who, where and whether somebody drew them.
    fn shown(&self) -> Vec<(Option<String>, FacePlace, bool)> {
        self.faces().into_iter().map(|face| (face.person.map(|person| person.name), face.place, face.drawn)).collect()
    }

    /// The photo as the server sends it, turned or cropped to the picture `geometry`.
    fn edited(&self, geometry: Uuid) -> Value {
        let mut asset = self.home.asset(self.id, false, self.home.anna);
        asset["edit"] = json!({
            "settings": {
                "mirrored": false, "quarterTurns": 1, "straighten": 0.0,
                "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
            }, "state": "ready",
            "rendering": { "id": Uuid::now_v7(), "geometryId": geometry, "width": 3, "height": 4, "size": 10 },
        });
        asset
    }

    fn pending(&self) -> u32 {
        self.home.store.pending_changes().expect("pending")
    }
}

fn ada() -> (Option<String>, FacePlace, bool) {
    (Some("Ada".to_owned()), FOUND, false)
}

fn drawn(name: Option<&str>, place: FacePlace) -> (Option<String>, FacePlace, bool) {
    (name.map(str::to_owned), place, true)
}

fn at(id: Uuid, asset: Uuid, person: Option<Uuid>, place: FacePlace) -> Value {
    let FacePlace { left, top, width, height } = place;
    json!({
        "id": id, "assetId": asset, "personId": person, "left": left, "top": top, "width": width, "height": height,
    })
}

#[test]
fn a_drawn_face_shows_at_once_and_stays_once_the_server_has_it() {
    let photo = Photo::new();
    let (face, _) = photo.draw("Bea");
    let expected = [ada(), drawn(Some("Bea"), PLACE)];
    assert_eq!(photo.shown(), expected);
    assert!(photo.home.store.face_picture(&face.to_string()).expect("picture").expect("known").is_only_here);

    photo.home.sync(&json!({}));
    assert_eq!(photo.shown(), expected, "still queued");
    let epoch = photo.home.store.begin_refresh();
    photo.home.send();
    photo.home.send();
    photo.home.sync_since(epoch, &json!({}));
    assert_eq!(photo.shown(), expected, "a sync that began before the server had it");

    let bea = Uuid::now_v7();
    photo.home.sync(&json!({
        "people": [person(bea, photo.home.personal, Some("Bea"), None)],
        "faces": [at(face, photo.id, Some(bea), PLACE)],
    }));
    let [_, brought] = &photo.faces()[..] else { panic!("two faces") };
    assert_eq!((brought.id.clone(), brought.place), (face.to_string(), PLACE));
    assert!(!photo.home.store.face_picture(&face.to_string()).expect("picture").expect("known").is_only_here);
}

#[test]
fn undoing_a_drawn_face_removes_it_with_who_it_was() {
    let photo = Photo::new();
    let (_, undo) = photo.draw("Bea");
    photo.undo(undo);
    assert_eq!(photo.shown(), [ada()]);
    assert_eq!(photo.home.names(LibraryFilter::All), [("Ada".to_owned(), 1)]);
    for _ in 0..4 {
        photo.home.send();
        photo.home.sync(&json!({}));
        assert_eq!(photo.shown(), [ada()]);
    }
    assert_eq!(photo.pending(), 0);
}

#[test]
fn a_refused_face_takes_along_all_that_was_said_about_it() {
    let photo = Photo::new();
    let (face, undo) = photo.draw("Bea");
    photo.decide(vec![PeopleChange::MoveFace { face: face.to_string(), place: OTHER, geometry: None }]);
    photo.decide(vec![PeopleChange::Rename { person: photo.ada.to_string(), name: "Adele".to_owned() }]);
    photo.undo(undo);
    assert_eq!(photo.pending(), 6);

    photo.home.refuse();
    assert_eq!(photo.pending(), 1, "only the name of someone else is left");
    assert_eq!(photo.shown(), [(Some("Adele".to_owned()), FOUND, false)]);
}

#[test]
fn a_moved_frame_goes_back_when_it_is_undone_or_refused() {
    let photo = Photo::new();
    let (face, _) = photo.draw("Bea");
    let to = |place| vec![PeopleChange::MoveFace { face: face.to_string(), place, geometry: None }];
    let version = || photo.home.store.face_picture(&face.to_string()).expect("picture").expect("known").version;
    let before = version();
    assert_eq!(photo.decide(to(PLACE)), [], "it is there already");
    photo.home.send();
    photo.home.send();
    photo.home.send();
    photo.home.sync(&json!({ "faces": [at(face, photo.id, None, PLACE)] }));

    let undo = photo.decide(to(OTHER));
    assert_eq!(photo.faces()[1].place, OTHER);
    assert_ne!(version(), before, "another part of the photo");
    photo.home.sync(&json!({ "faces": [at(face, photo.id, None, PLACE)] }));
    assert_eq!(photo.faces()[1].place, OTHER, "still queued");
    photo.undo(undo);
    assert_eq!((photo.faces()[1].place, version()), (PLACE, before));

    photo.home.send();
    photo.home.send();
    photo.home.sync(&json!({}));
    photo.decide(to(OTHER));
    photo.home.refuse();
    assert_eq!(photo.faces()[1].place, PLACE);
}

#[test]
fn an_undo_leaves_a_frame_somebody_moved_since() {
    let photo = Photo::new();
    let (face, _) = photo.draw("Bea");
    let undo = photo.decide(vec![PeopleChange::MoveFace { face: face.to_string(), place: OTHER, geometry: None }]);
    let elsewhere = FacePlace { top: 0.7, ..OTHER };
    photo.decide(vec![PeopleChange::MoveFace { face: face.to_string(), place: elsewhere, geometry: None }]);
    photo.undo(undo);
    assert_eq!(photo.faces()[1].place, elsewhere);
}

#[test]
fn a_dismissed_face_comes_back_as_who_it_was() {
    let photo = Photo::new();
    let dismiss = || vec![PeopleChange::DismissFace { face: photo.face.to_string() }];
    let undo = photo.decide(dismiss());
    assert_eq!(photo.shown(), []);
    assert_eq!(photo.home.names(LibraryFilter::All), [("Ada".to_owned(), 0)]);
    assert_eq!(photo.decide(dismiss()), [], "there is no such face any more");
    photo.undo(undo);
    assert_eq!(photo.shown(), [ada()]);

    for _ in 0..3 {
        photo.home.send();
    }
    photo.home.sync(&json!({}));
    let undo = photo.decide(dismiss());
    photo.home.send();
    photo.home.sync(&json!({ "tombstones": [{ "kind": "face", "id": photo.face }] }));
    assert_eq!(photo.shown(), [], "gone on the server too");
    photo.undo(undo);
    assert_eq!(photo.shown(), [ada()], "which brings it back once it has the undo");
}

#[test]
fn a_refused_dismissal_shows_the_face_again() {
    let photo = Photo::new();
    photo.decide(vec![PeopleChange::DismissFace { face: photo.face.to_string() }]);
    photo.home.sync(&json!({ "faces": [face(photo.face, photo.id, Some(photo.ada), 0.1, 0.2)] }));
    assert_eq!(photo.shown(), [], "still queued");
    photo.home.refuse();
    assert_eq!(photo.shown(), [ada()]);
}

#[test]
fn a_frame_drawn_in_another_picture_of_the_photo_does_not_show() {
    let photo = Photo::new();
    let (face, _) = photo.draw("Bea");
    let geometry = Uuid::now_v7();
    // Another device turned the photo; the server will refuse what waits.
    photo.home.sync(&json!({
        "assets": [photo.edited(geometry)], "faces": [at(photo.face, photo.id, Some(photo.ada), OTHER)],
    }));
    let shown = photo.home.store.faces_in(photo.home.key(photo.id)).expect("faces");
    assert_eq!(shown.geometry, Some(geometry.to_string()));
    assert_eq!(photo.shown(), [(Some("Ada".to_owned()), OTHER, false)]);
    photo.home.refuse();
    assert_eq!((photo.pending(), photo.faces().len()), (0, 1));

    let now = photo.adding(face, PLACE, Some(geometry));
    let Some(Command::AddFace(sent)) = now.command() else { panic!("a command") };
    assert_eq!((sent.face_id, sent.asset_id, sent.geometry_id), (face, photo.id, Some(geometry)));
    photo.decide(vec![now]);
    assert_eq!(photo.shown()[1], drawn(None, PLACE));
}

#[test]
fn refuses_what_the_server_will_refuse() {
    let photo = Photo::new();
    let (asset, face) = (photo.id.to_string(), photo.face.to_string());
    let check = |face: &str, place, geometry| photo.home.store.check_frame(&asset, face, place, geometry);
    let new = Uuid::now_v7().to_string();
    check(&new, PLACE, None).expect("free");
    assert!(matches!(check(&new, PLACE, Some(&new)), Err(Error::PictureChanged)));
    let nearly = FacePlace { left: FOUND.left + 0.05, ..FOUND };
    assert!(matches!(check(&new, nearly, None), Err(Error::PlaceTaken)));
    check(&face, nearly, None).expect("its own place");
    // A third of what both cover.
    check(&new, FacePlace { left: FOUND.left + 0.1, ..FOUND }, None).expect("beside it");
    let nowhere = FacePlace { width: 0.0, height: 0.0, ..FOUND };
    check(&new, nowhere, None).expect("nothing overlaps");

    assert!(matches!(photo.home.store.check_frame(&new, &face, PLACE, None), Err(Error::UnknownAsset)));
    assert_eq!(photo.home.store.asset_of_face(&new).expect("asset"), None);
    assert_eq!(photo.home.store.asset_of_face(&face).expect("asset"), Some(asset.clone()));
}

#[test]
fn a_photo_deleted_meanwhile_takes_its_frames_along() {
    let photo = Photo::new();
    let (face, undo) = photo.draw("Bea");
    photo.home.sync(&json!({ "tombstones": [{ "kind": "asset", "id": photo.id }] }));
    assert_eq!(photo.home.store.asset_of_face(&face.to_string()).expect("asset"), None);
    photo.undo(undo);
    photo.home.refuse();
    assert_eq!(photo.pending(), 0);
    let gone = Uuid::now_v7().to_string();
    let changes = [
        PeopleChange::AddFace { face: gone.clone(), asset: gone.clone(), place: PLACE, geometry: None },
        PeopleChange::MoveFace { face: gone.clone(), place: PLACE, geometry: None },
        PeopleChange::DismissFace { face: gone },
    ];
    for change in changes {
        assert_eq!(photo.decide(vec![change]), []);
    }
}

#[test]
fn a_page_of_the_sync_does_not_read_all_faces() {
    let home = Household::new();
    let connection = lock(&home.store.reader);
    for condition in [
        "on_server = 0",
        "left != server_left OR top != server_top OR width != server_width OR height != server_height",
    ] {
        let plan: String = connection
            .query_row(&format!("EXPLAIN QUERY PLAN UPDATE faces SET left = 0 WHERE {condition}"), [], |row| row.get(3))
            .expect("plan");
        assert!(plan.contains("INDEX faces_"), "{plan}");
    }
}

#[test]
fn a_face_that_goes_is_a_loss_and_one_that_only_comes_and_goes_with_the_queue_is_none() {
    let photo = Photo::new();
    let store = &photo.home.store;
    let lost = |of: &str| {
        let lost = store.take_loss();
        assert!(!store.take_loss(), "{of}, once");
        lost
    };
    assert!(lost("whatever an earlier run left"));

    let another = Uuid::now_v7();
    photo.home.sync(&json!({ "faces": [face(another, photo.id, None, 0.5, 0.1)] }));
    photo.draw("Ben");
    assert!(!lost("one that came"));
    photo.decide(vec![PeopleChange::DismissFace { face: photo.face.to_string() }]);
    assert!(lost("a dismissed one"));
    for _ in 0..2 {
        photo.home.sync(&json!({}));
        assert!(!lost("those of the queue in a sync that brings nothing"));
    }
    photo.home.sync(&json!({ "tombstones": [{ "kind": "face", "id": another }] }));
    assert!(lost("one the server deleted"));
    photo.home.sync(&json!({ "faces": [face(another, photo.id, None, 0.5, 0.1)] }));
    assert!(!lost("one that came again"));
    photo.home.sync(&json!({ "tombstones": [{ "kind": "libraryFaces", "id": photo.home.personal }] }));
    assert!(lost("all of a library"));
}
