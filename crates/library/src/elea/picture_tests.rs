//! The pictures on the disk of what went away.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::server_tests::{ASSET, DEVICE, holding_back, one_user, quit, signed_in, walk};
use super::testing::{MemorySecrets, PASSWORD, TestServer, eventually, jpeg, open, paths, wait_for};
use crate::media::MediaKind;
use crate::{Event, ImageSize, Library, Scope};

fn pictures(directory: &tempfile::TempDir) -> Vec<PathBuf> {
    let mut files = walk(&paths(directory).cache);
    files.sort_unstable();
    files
}

fn first_key(library: &Library) -> i64 {
    library.timeline(&Scope::Library).expect("timeline")[0].key
}

fn picture() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(jpeg(1), "image/jpeg")
}

async fn answer(server: &MockServer, address: &str, answer: ResponseTemplate) {
    Mock::given(path(address)).respond_with(answer).with_priority(1).mount(server).await;
}

/// A library that keeps the picture of the one photo there is.
fn with_a_picture(
    runtime: &tokio::runtime::Runtime,
) -> (MockServer, Library, std::sync::mpsc::Receiver<Event>, tempfile::TempDir, MemorySecrets) {
    let server = runtime.block_on(async {
        let server = one_user().await;
        answer(&server, &format!("/api/assets/{ASSET}/thumbnail"), picture()).await;
        // The queue waits.
        answer(&server, "/api/commands", ResponseTemplate::new(503)).await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    library.image(first_key(&library), ImageSize::Regular).expect("a picture");
    assert_eq!(pictures(&directory).len(), 1);
    (server, library, events, directory, secrets)
}

#[test]
fn hidden_without_the_server_a_photo_leaves_no_picture_and_none_of_its_faces() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload(&anna, 1);
    server.wait_for_picture(&anna, photo);
    server.find_people(&anna, false, &[(Some("Ada"), &[photo])]);
    let (library, _events, directory, _secrets) = signed_in(&server, &anna, 1);
    let key = first_key(&library);
    eventually(|| !library.faces(key).expect("faces").faces.is_empty());
    for size in [ImageSize::Regular, ImageSize::Full] {
        library.image(key, size).expect("a picture");
    }
    library.face(&library.faces(key).expect("faces").faces[0].id).expect("a face");
    assert_eq!(pictures(&directory).len(), 3);
    server.stop();

    library.hide(&[key]).expect("hide");

    eventually(|| pictures(&directory).is_empty());
}

#[test]
fn a_picture_that_arrives_after_its_photo_went_is_not_kept() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (server, asked, go) = runtime.block_on(holding_back(format!("/api/assets/{ASSET}/thumbnail"), picture()));
    runtime.block_on(answer(&server, "/api/commands", ResponseTemplate::new(503)));
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let key = first_key(&library);

    std::thread::scope(|scope| {
        let fetching = scope.spawn(|| library.image(key, ImageSize::Regular));
        asked.recv_timeout(Duration::from_secs(10)).expect("on its way");
        library.hide(&[key]).expect("hide");
        eventually(|| !library.inner.store.has_loss());
        drop(go);
        fetching.join().expect("no panic").expect("shown to whoever still waited for it");
    });

    assert_eq!(pictures(&directory), Vec::<PathBuf>::new());
}

#[test]
fn one_that_is_being_written_while_its_photo_goes_is_deleted_after_it() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (_server, library, _events, directory, _secrets) = with_a_picture(&runtime);
    let inner = &library.inner;

    std::thread::scope(|scope| {
        let keeping = inner.keeping_pictures.read().expect("lock");
        inner.store.enqueue_hiding(&[first_key(&library)], 1).expect("hide");
        let (over, dropped) = std::sync::mpsc::channel();
        scope.spawn(move || over.send(inner.drop_gone_pictures()));
        assert!(dropped.recv_timeout(Duration::from_millis(100)).is_err(), "still being written");
        inner.media.write(MediaKind::Preview, ASSET, Some(1), b"late").expect("write");
        drop(keeping);
        dropped.recv_timeout(Duration::from_secs(10)).expect("over").expect("dropped");
    });

    assert_eq!(pictures(&directory), Vec::<PathBuf>::new());
}

#[test]
fn a_sync_that_breaks_off_takes_the_pictures_of_what_it_buried() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (server, library, events, directory, _secrets) = with_a_picture(&runtime);
    let nothing: Value = json!([]);
    let page = json!({
        "users": nothing, "libraries": nothing, "stacks": nothing, "assets": nothing, "albums": nothing,
        "albumAssets": nothing, "tombstones": [{ "kind": "asset", "id": ASSET }], "cursor": "2", "hasMore": true,
        "trashDays": 30,
    });
    runtime.block_on(async {
        for (after, answer) in
            [("1", ResponseTemplate::new(200).set_body_json(page)), ("2", ResponseTemplate::new(500))]
        {
            let given = Mock::given(path("/api/sync")).and(query_param("after", after));
            given.respond_with(answer).with_priority(1).mount(&server).await;
        }
    });

    library.refresh();
    wait_for(&events, |event| matches!(event, Event::RefreshFailed(..)));

    assert_eq!(pictures(&directory), Vec::<PathBuf>::new());
}

#[test]
fn a_face_the_server_deleted_leaves_no_picture_and_its_photo_keeps_its_own() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (server, library, events, directory, _secrets) = with_a_picture(&runtime);
    let kept = pictures(&directory);
    // The mocked server gives the user and their library one id.
    let personal = library.session().expect("signed in").file.user_id;
    let mut cursor = 1;
    let mut says = |rows: Value| {
        let mut page = json!({
            "users": [], "libraries": [], "stacks": [], "assets": [], "albums": [], "albumAssets": [],
            "tombstones": [], "cursor": (cursor + 1).to_string(), "hasMore": false, "trashDays": 30,
        });
        page.as_object_mut().expect("a page").extend(rows.as_object().expect("rows").clone());
        let given = Mock::given(path("/api/sync")).and(query_param("after", cursor.to_string()));
        runtime.block_on(
            given.respond_with(ResponseTemplate::new(200).set_body_json(page)).with_priority(1).mount(&server),
        );
        cursor += 1;
        library.refresh();
        wait_for(&events, |event| *event == Event::RefreshFinished);
    };

    for kind in ["face", "libraryFaces"] {
        let face = Uuid::now_v7();
        runtime.block_on(answer(&server, &format!("/api/faces/{face}/thumbnail"), picture()));
        let place = json!({
            "id": face, "assetId": ASSET, "personId": null, "left": 0.1, "top": 0.1, "width": 0.2, "height": 0.2,
        });
        says(json!({ "faces": [place] }));
        library.face(&face.to_string()).expect("a face");
        assert_eq!(pictures(&directory).len(), 2);

        let gone = if kind == "face" { face.to_string() } else { personal.clone() };
        says(json!({ "tombstones": [{ "kind": kind, "id": gone }] }));

        assert_eq!(pictures(&directory), kept, "{kind}");
    }
}

#[test]
fn what_earlier_versions_left_goes_with_the_next_start() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (server, library, events, directory, secrets) = with_a_picture(&runtime);
    quit(library, &events);
    // Nothing the server says takes part in it.
    drop(server);
    let kept = pictures(&directory);
    let media = paths(&directory).cache.join("media");
    for kind in ["thumbnails", "previews", "wide-previews", "album-thumbnails", "album-previews", "originals", "faces"]
    {
        let gone = Uuid::now_v7().to_string();
        let shard = media.join(kind).join(&gone[..2]);
        std::fs::create_dir_all(&shard).expect("directory");
        for name in [gone.clone(), format!("{gone}.00000001"), format!("{gone}.00000002"), format!(".{gone}.0.1.0")] {
            std::fs::write(shard.join(name), "of a photo that went").expect("write");
        }
    }
    assert_eq!(pictures(&directory).len(), 29);

    let (library, _events) = open(&paths(&directory), &secrets);

    eventually(|| pictures(&directory) == kept);
    library.kept_image(first_key(&library), ImageSize::Regular).expect("still kept");
}

#[test]
fn pictures_that_could_not_be_deleted_are_with_the_next_refresh() {
    use std::os::unix::fs::PermissionsExt;

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (_server, library, events, directory, _secrets) = with_a_picture(&runtime);
    let shard = pictures(&directory)[0].parent().expect("a directory").to_owned();
    let allow = |mode| std::fs::set_permissions(&shard, std::fs::Permissions::from_mode(mode)).expect("permissions");
    allow(0o500);
    library.inner.store.enqueue_hiding(&[first_key(&library)], 1).expect("hide");

    assert!(library.inner.drop_gone_pictures().is_err());
    library.refresh();
    wait_for(&events, |event| matches!(event, Event::RefreshFailed(..)));
    assert_eq!(pictures(&directory).len(), 1);
    allow(0o700);
    library.refresh();
    wait_for(&events, |event| *event == Event::RefreshFinished);

    assert_eq!(pictures(&directory), Vec::<PathBuf>::new());
}
