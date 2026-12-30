//! Restores of real snapshots into fresh data directories, and every way a restore is refused.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode};
use elea_protocol::ResourceRole;
use rusqlite::{Connection, params};
use tempfile::TempDir;
use uuid::Uuid;

use super::{RestoreError, Restored, check_secret_key, restore, verify};
use crate::config::DATABASE_FILE;
use crate::db;
use crate::db::immich::NewSource;
use crate::storage::{Problem, Sha256, Storage};
use crate::store::{self, Store};
use crate::testing::{PASSWORD, TestApp, fixtures, request};

/// A server with two of Anna's assets and a snapshot of it.
struct Source {
    app: TestApp,
    _media: TempDir,
    photo: Uuid,
    photo_bytes: Vec<u8>,
    video: Uuid,
    video_bytes: Vec<u8>,
    snapshot: PathBuf,
}

async fn source() -> Source {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let media = tempfile::tempdir().expect("temporary directory");
    let photo_file = fixtures::picture(media.path(), "photo.jpg", 0);
    let video_file = fixtures::video(media.path(), "video.mp4");
    let photo = app.ingest(&anna.id, &photo_file, ResourceRole::Photo, "IMG_0001.JPG").await;
    let video = app.ingest(&anna.id, &video_file, ResourceRole::Video, "IMG_0002.MP4").await;
    let snapshot = crate::snapshots::make(app.state()).await.expect("snapshot");
    let snapshot = app.state().config().data_dir.join("snapshots").join(snapshot.name);
    Source {
        photo_bytes: std::fs::read(&photo_file).expect("photo"),
        video_bytes: std::fs::read(&video_file).expect("video"),
        app,
        _media: media,
        photo,
        video,
        snapshot,
    }
}

/// An empty data directory with a copy of the source's originals, as a file backup brings them back.
fn target(source: &Source) -> (TempDir, PathBuf) {
    let root = tempfile::tempdir().expect("temporary directory");
    let data = root.path().join("data");
    copy_dir(&source.app.state().config().data_dir.join("originals"), &data.join("originals"));
    (root, data)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("directory");
    for entry in std::fs::read_dir(from).expect("read") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy");
        }
    }
}

fn run(snapshot: &Path, data: &Path) -> Result<Restored, RestoreError> {
    restore(snapshot, data, None, &mut |_| ControlFlow::Continue(()))
}

/// The files in the data directory besides the originals.
fn files(data: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(data)
        .expect("read")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|name| name != "originals")
        .collect();
    names.sort();
    names
}

fn original(data: &Path, bytes: &[u8]) -> PathBuf {
    Storage::at(data).original_path(Sha256::of(bytes))
}

#[tokio::test]
async fn a_restored_snapshot_serves_the_same_assets() {
    let source = source().await;
    let (_root, data) = target(&source);
    let mut reported = Vec::new();

    let restored = restore(&source.snapshot, &data, None, &mut |progress| {
        reported.push(progress);
        ControlFlow::Continue(())
    })
    .expect("restore");

    let bytes = u64::try_from(source.photo_bytes.len() + source.video_bytes.len()).expect("size");
    assert_eq!(restored, Restored { originals: 2, bytes });
    assert_eq!(reported.len(), 2);
    assert_eq!(reported.last().map(|last| (last.checked, last.total, last.checked_bytes)), Some((2, 2, bytes)));
    assert_eq!(files(&data), ["elea.lock", DATABASE_FILE]);

    let app = TestApp::with(|config| config.data_dir.clone_from(&data));
    let signed_in = app.sign_in("anna", PASSWORD).await;
    assert_eq!(signed_in.status, StatusCode::NO_CONTENT);
    let cookie = signed_in.session_cookie().expect("a session");
    for (asset, bytes) in [(source.photo, &source.photo_bytes), (source.video, &source.video_bytes)] {
        let shown =
            app.send(request(Method::GET, &format!("/api/assets/{asset}")).header("cookie", &cookie).empty()).await;
        assert_eq!(shown.status, StatusCode::OK);
        let resource = shown.json()["resources"][0]["id"].as_str().expect("a resource").to_owned();
        let served = app
            .send(
                request(Method::GET, &format!("/api/assets/{asset}/resources/{resource}/original"))
                    .header("cookie", &cookie)
                    .empty(),
            )
            .await;
        assert_eq!((served.status, served.body.as_ref()), (StatusCode::OK, bytes.as_slice()));
    }
}

#[tokio::test]
async fn imports_of_uploaded_files_end_and_those_from_a_folder_go_on() {
    let source = source().await;
    for (name, folder, state, started) in [
        ("arriving", None, "collecting", None),
        ("half", None, "running", Some(1)),
        ("over", None, "done", Some(1)),
        ("disk", Some("disk"), "paused", Some(1)),
    ] {
        let user = source.app.sign_up(name, false).await.id;
        let import = params![name, user, folder, state, started];
        let sql = "INSERT INTO imports (id, user_id, folder, state, created_at, changed_at, started_at) \
                   VALUES (?1, ?2, ?3, ?4, 1, 1, ?5)";
        source.app.store().exclusively(|conn| conn.execute(sql, import)).expect("an import");
    }
    let snapshot = crate::snapshots::make(source.app.state()).await.expect("snapshot");
    let snapshot = source.app.state().config().data_dir.join("snapshots").join(snapshot.name);
    let (_root, data) = target(&source);

    run(&snapshot, &data).expect("restore");

    let conn = Connection::open(data.join(DATABASE_FILE)).expect("open");
    let imports: String = conn
        .query_row("SELECT group_concat(id || ' ' || state, ', ' ORDER BY id) FROM imports", [], |row| row.get(0))
        .expect("imports");
    assert_eq!(imports, "disk paused, half cancelled, over done");
}

#[tokio::test]
async fn missing_and_damaged_originals_are_listed_and_nothing_is_restored() {
    let source = source().await;
    let (_root, data) = target(&source);
    let photo = original(&data, &source.photo_bytes);
    let video = original(&data, &source.video_bytes);
    std::fs::remove_file(&photo).expect("remove");
    let mut damaged = source.video_bytes.clone();
    damaged[100] ^= 0xff;
    std::fs::write(&video, damaged).expect("damage");

    let result = run(&source.snapshot, &data);

    let Err(RestoreError::Incomplete(listed)) = result else { panic!("restored: {result:?}") };
    let mut listed: Vec<_> = listed.iter().map(|damaged| (damaged.path.clone(), damaged.problem.to_string())).collect();
    listed.sort();
    let mut expected = vec![(photo, Problem::Missing.to_string()), (video, Problem::Hash.to_string())];
    expected.sort();
    assert_eq!(listed, expected);
    assert_eq!(files(&data), ["elea.lock"], "no database and no temporary copy");
}

#[tokio::test]
async fn stops_between_two_originals_when_told_to() {
    let source = source().await;
    let (_root, data) = target(&source);
    let mut read = 0;

    let result = restore(&source.snapshot, &data, None, &mut |_| {
        read += 1;
        ControlFlow::Break(())
    });

    assert!(matches!(result, Err(RestoreError::Stopped)), "{result:?}");
    assert_eq!(read, 1);
    assert_eq!(files(&data), ["elea.lock"]);
}

#[tokio::test]
async fn an_original_of_the_wrong_size_is_listed() {
    let source = source().await;
    let (_root, data) = target(&source);
    std::fs::write(original(&data, &source.photo_bytes), b"short").expect("truncate");

    let result = run(&source.snapshot, &data);

    let Err(RestoreError::Incomplete(listed)) = result else { panic!("restored: {result:?}") };
    assert_eq!(listed.len(), 1);
    assert!(matches!(listed[0].problem, Problem::Size { found: 5 }));
}

#[tokio::test]
async fn replaces_the_empty_database_of_a_fresh_server() {
    let source = source().await;
    let (_root, data) = target(&source);
    drop(Store::open(&data.join(DATABASE_FILE)).expect("a fresh server's database"));

    run(&source.snapshot, &data).expect("restore");

    let app = TestApp::with(|config| config.data_dir.clone_from(&data));
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 2);
}

#[tokio::test]
async fn refuses_a_data_directory_with_a_library() {
    let source = source().await;
    let data = source.app.state().config().data_dir.clone();
    let before = std::fs::read(data.join(DATABASE_FILE)).expect("database");

    let result = run(&source.snapshot, &data);

    assert!(matches!(result, Err(RestoreError::NotEmpty)), "{result:?}");
    assert_eq!(std::fs::read(data.join(DATABASE_FILE)).expect("database"), before);
}

#[tokio::test]
async fn refuses_while_a_server_uses_the_data_directory() {
    let source = source().await;
    let (_root, data) = target(&source);
    let _server = crate::lock::lock(&data).expect("lock");

    let result = run(&source.snapshot, &data);

    assert!(matches!(result, Err(RestoreError::Locked(_))), "{result:?}");
    assert!(!data.join(DATABASE_FILE).exists());
}

#[tokio::test]
async fn refuses_snapshots_that_are_not_complete_elea_databases() {
    let source = source().await;
    let (root, _) = target(&source);
    let snapshot = std::fs::read(&source.snapshot).expect("snapshot");
    let truncated = root.path().join("truncated.sqlite");
    std::fs::write(&truncated, &snapshot[..snapshot.len() / 2]).expect("truncated copy");
    let text = root.path().join("text.sqlite");
    std::fs::write(&text, "not a database at all, just some text that is long enough to look like a header")
        .expect("text");
    let empty = root.path().join("empty.sqlite");
    Connection::open(&empty).expect("empty").execute_batch("CREATE TABLE other (x)").expect("another database");

    for file in [truncated, text, empty, root.path().join("missing.sqlite")] {
        // A directory of its own each time: a process forked by a parallel test briefly shares the last one's lock.
        let (_target, data) = target(&source);
        let result = run(&file, &data);
        assert!(matches!(result, Err(RestoreError::Unreadable(_))), "{}: {result:?}", file.display());
        assert_eq!(files(&data), ["elea.lock"], "{}", file.display());
    }
}

#[tokio::test]
async fn refuses_a_snapshot_of_a_newer_server() {
    let source = source().await;
    let (root, data) = target(&source);
    let newer = root.path().join("newer.sqlite");
    std::fs::copy(&source.snapshot, &newer).expect("copy");
    let conn = Connection::open(&newer).expect("open");
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0)).expect("version");
    conn.execute_batch(&format!("PRAGMA user_version = {}", version + 1)).expect("newer");
    drop(conn);

    let result = run(&newer, &data);

    assert!(matches!(result, Err(RestoreError::TooNew { found, latest }) if found == latest + 1), "{result:?}");
    assert_eq!(files(&data), ["elea.lock"]);
}

#[tokio::test]
async fn migrates_a_snapshot_of_an_older_server() {
    let source = source().await;
    let (root, data) = target(&source);
    let older = root.path().join("older.sqlite");
    std::fs::copy(&source.snapshot, &older).expect("copy");
    let mut conn = Connection::open(&older).expect("open");
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0)).expect("version");
    let earlier = usize::try_from(version - 1).expect("a version");
    crate::store::migrate_to(&mut conn, earlier).expect("as before the latest migration");
    drop(conn);

    run(&older, &data).expect("restore");

    let restored = Connection::open(data.join(DATABASE_FILE)).expect("open");
    let migrated: i64 = restored.query_row("PRAGMA user_version", [], |row| row.get(0)).expect("version");
    assert_eq!(migrated, version);
    let journal: String = restored.query_row("PRAGMA journal_mode", [], |row| row.get(0)).expect("mode");
    assert_eq!(journal, "delete");
}

#[tokio::test]
async fn removes_what_an_interrupted_restore_left() {
    let source = source().await;
    let (_root, data) = target(&source);
    std::fs::write(data.join(".elea-restore-abc.tmp"), "half a copy").expect("leftover");

    run(&source.snapshot, &data).expect("restore");

    assert_eq!(files(&data), ["elea.lock", DATABASE_FILE]);
}

#[tokio::test]
async fn verify_lists_what_is_missing_beside_a_running_server() {
    let source = source().await;
    let data = source.app.state().config().data_dir.clone();

    let complete = verify(source.app.store(), Storage::at(&data), |_| {}).await.expect("verify");
    std::fs::remove_file(original(&data, &source.video_bytes)).expect("remove");
    let incomplete = verify(source.app.store(), Storage::at(&data), |_| {}).await.expect("verify");

    assert!(complete.is_empty());
    assert_eq!(incomplete.len(), 1);
    assert_eq!(incomplete[0].sha256, Sha256::of(&source.video_bytes));
    assert!(matches!(incomplete[0].problem, Problem::Missing));
}

/// Stores an Immich source of the first user, with its API key sealed under the server's secret key.
async fn immich_source(app: &TestApp) -> Uuid {
    let id = Uuid::now_v7();
    let sealed =
        app.state().secrets().seal(b"immich-api-key".to_vec(), id.as_bytes().to_vec()).await.expect("seal the key");
    app.store()
        .write(move |tx| {
            let user = tx.query_row("SELECT id FROM users", [], |row| db::uuid(row, 0))?;
            let source = NewSource {
                id,
                user,
                base_url: "https://immich.example",
                api_key: &sealed,
                immich_user_id: "immich-user",
                immich_user_name: "Anna",
            };
            db::immich::insert(tx, &source, 0)?;
            Ok::<_, store::Error>(())
        })
        .await
        .expect("insert the source");
    id
}

#[tokio::test]
async fn the_secret_key_check_lists_the_api_keys_it_cannot_open() {
    let app = TestApp::new();
    app.sign_up("anna", false).await;
    let elsewhere = tempfile::tempdir().expect("directory");
    let missing = elsewhere.path().join("missing.key");
    assert!(check_secret_key(app.store(), missing.clone()).await.expect("check").is_empty(), "nothing sealed yet");

    let source = immich_source(&app).await;
    let key_file = app.state().config().secret_key_file.clone();
    let other = elsewhere.path().join("other.key");
    std::fs::write(&other, [7; 32]).expect("another key");
    let short = elsewhere.path().join("short.key");
    std::fs::write(&short, [7; 31]).expect("a short key");

    assert!(check_secret_key(app.store(), key_file).await.expect("check").is_empty());
    for (file, reason) in [(missing, "is missing"), (other, "cannot be opened"), (short, "does not hold 32 bytes")] {
        let sealed = check_secret_key(app.store(), file).await.expect("check");
        assert_eq!(sealed.len(), 1, "{reason}");
        let message = sealed[0].to_string();
        assert!(message.starts_with(&format!("Immich source {source}: ")), "{message}");
        assert!(message.contains(reason), "{message}");
    }
}

#[tokio::test]
async fn the_secret_key_check_lists_oidc_client_secrets_it_cannot_open() {
    let app = TestApp::new();
    let id = uuid::Uuid::now_v7();
    let client_secret = app.state().secrets().seal(b"secret".to_vec(), id.as_bytes().to_vec()).await.expect("sealed");
    let provider = db::oidc::Provider {
        id,
        name: "Authentik".to_owned(),
        issuer: "https://auth.example.org/".to_owned(),
        client_id: "elea".to_owned(),
        client_secret,
        enabled: true,
    };
    app.store()
        .write(move |tx| Ok::<_, store::Error>(db::oidc::insert(tx, &provider, 0)?))
        .await
        .expect("insert the provider");
    let elsewhere = tempfile::tempdir().expect("directory");
    let other = elsewhere.path().join("other.key");
    std::fs::write(&other, [7; 32]).expect("another key");

    assert!(
        check_secret_key(app.store(), app.state().config().secret_key_file.clone()).await.expect("check").is_empty()
    );
    let sealed = check_secret_key(app.store(), other).await.expect("check");
    assert_eq!(sealed.len(), 1);
    assert!(sealed[0].to_string().starts_with(&format!("OIDC provider {id}: ")), "{}", sealed[0]);
}
