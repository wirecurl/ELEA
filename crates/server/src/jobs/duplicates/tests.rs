use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use axum::http::Method;
use serde_json::json;
use uuid::Uuid;

use super::corpus::{convert, photo, reencode, video};
use super::{Search, check, run, run_batch};
use crate::api::{answer, command, invite, move_to, shared_with};
use crate::error::Error;
use crate::testing::{Session, TestApp, request};

const TAKEN: &str = "-DateTimeOriginal=2024:05:01 12:00:00";
const CAMERA: [&str; 5] = ["-OffsetTimeOriginal=+02:00", "-Make=Elea", "-Model=Test Camera", "-FNumber=4", "-ISO=100"];

fn tags(extra: &[&str]) -> Vec<String> {
    CAMERA.iter().chain(extra).map(|tag| (*tag).to_owned()).collect()
}

/// Uploads `file` for `session`, derives its renditions and hashes, and returns the asset.
async fn add(app: &TestApp, session: &Session, file: &Path) -> Uuid {
    let role = if file.extension().is_some_and(|extension| extension == "mp4") { "video" } else { "photo" };
    let asset = app.upload(session, role, file).await;
    super::super::derive::run(app.state(), asset).await.expect("derive");
    asset
}

/// Runs the finder until every asset is checked.
async fn find(app: &TestApp) {
    for _ in 0..100 {
        run(app.state()).await.expect("find duplicates");
        if app.query_i64(UNCHECKED, []).await == 0 {
            return;
        }
    }
    panic!("the finder never finished");
}

const UNCHECKED: &str = "SELECT count(*) FROM assets a LEFT JOIN duplicate_checks c ON c.asset_id = a.id \
     WHERE a.phash IS NOT NULL AND a.trashed_at IS NULL AND (c.asset_id IS NULL OR c.phash <> a.phash)";

/// The members of every group of `status`, as sets of asset ids.
async fn groups(app: &TestApp, status: &'static str) -> BTreeSet<BTreeSet<Uuid>> {
    let rows: Vec<(String, String)> = app
        .store()
        .read(move |conn| {
            let mut statement = conn.prepare(
                "SELECT d.group_id, d.asset_id FROM duplicate_members d JOIN duplicate_groups g ON g.id = d.group_id \
                 WHERE g.status = ?1",
            )?;
            let rows =
                statement.query_map([status], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
            Ok::<_, Error>(rows)
        })
        .await
        .expect("groups");
    let mut by_group: BTreeMap<String, BTreeSet<Uuid>> = BTreeMap::new();
    for (group, asset) in rows {
        by_group.entry(group).or_default().insert(asset.parse().expect("id"));
    }
    by_group.into_values().collect()
}

fn refs(tags: &[String]) -> Vec<&str> {
    tags.iter().map(String::as_str).collect()
}

fn set<const N: usize>(assets: [Uuid; N]) -> BTreeSet<Uuid> {
    assets.into_iter().collect()
}

/// The cases of the concept's corpus: copies that must be suggested, and bursts, brackets, shots seconds apart and
/// edits that must not, however close their perceptual hashes are.
#[tokio::test]
async fn the_corpus_suggests_copies_and_never_bursts_brackets_neighbouring_shots_or_edits() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let d = dir.path();
    let mut names: BTreeMap<Uuid, &str> = BTreeMap::new();
    let mut files: Vec<(&str, PathBuf)> = Vec::new();

    let original = photo(d, "original", 1, (0, 0), &refs(&tags(&[TAKEN, "-SubSecTimeOriginal=250"])));
    files.push(("recompressed", convert(d, &original, "recompressed.jpg[Q=45]", &["copy"])));
    files.push(("resized", convert(d, &original, "resized.jpg[Q=85]", &["resize", "0.5"])));
    files.push(("stripped", convert(d, &original, "stripped.jpg[Q=70,keep=none]", &["thumbnail", "800"])));
    files.push(("original", original));

    let camera_heic = photo(d, "heic-source", 4, (0, 0), &[]);
    let heic = convert(d, &camera_heic, "photo.heic[Q=60]", &["copy"]);
    super::corpus::exiftool(&heic, &refs(&tags(&[TAKEN])));
    let compatible = convert(d, &heic, "compatible.jpg[Q=90]", &["copy"]);
    files.push(("heic", heic));
    files.push(("heic-jpeg", compatible));

    for frame in 0..3usize {
        let burst = tags(&[TAKEN, "-XMP-GCamera:BurstID=burst-5"]);
        files.push((
            ["burst-0", "burst-1", "burst-2"][frame],
            photo(d, &format!("burst{frame}"), 5, (frame * 4, frame * 2), &refs(&burst)),
        ));
    }

    let metered = photo(d, "bracket-0", 6, (0, 0), &refs(&tags(&[TAKEN, "-ExposureCompensation=0"])));
    let under = convert(d, &metered, "bracket-1.jpg[Q=92]", &["linear", "0.45", "0"]);
    super::corpus::exiftool(&under, &["-ExposureCompensation=-1.3"]);
    let over = convert(d, &metered, "bracket-2.jpg[Q=92]", &["linear", "1.8", "0"]);
    super::corpus::exiftool(&over, &["-ExposureCompensation=1.3"]);
    files.extend([("bracket-0", metered), ("bracket-1", under), ("bracket-2", over)]);

    files.push(("first-shot", photo(d, "first-shot", 7, (0, 0), &refs(&tags(&[TAKEN])))));
    let later = tags(&["-DateTimeOriginal=2024:05:01 12:00:03"]);
    files.push(("second-shot", photo(d, "second-shot", 7, (6, 3), &refs(&later))));

    let unedited = photo(d, "unedited", 8, (0, 0), &refs(&tags(&[TAKEN])));
    files.push(("graded", convert(d, &unedited, "graded.jpg[Q=90]", &["linear", "1.15 1.0 0.8", "10 0 -5"])));
    files.push(("cropped", convert(d, &unedited, "cropped.jpg[Q=90]", &["crop", "20", "15", "984", "738"])));
    files.push(("unedited", unedited));

    let clip = video(d, "clip", 9, 3.0, 20, 640);
    files.push((
        "clip-copy",
        reencode(d, &clip, "clip-copy.mp4", &["-vf", "scale=320:-2", "-c:v", "libx264", "-crf", "35"]),
    ));
    files.push(("clip-trimmed", reencode(d, &clip, "clip-trimmed.mp4", &["-t", "1.5", "-c:v", "libx264"])));
    files.push(("clip", clip));
    files.push(("other-clip", video(d, "other-clip", 10, 3.0, 20, 640)));

    for (name, file) in &files {
        names.insert(add(&app, &anna, file).await, name);
    }
    find(&app).await;

    let found: BTreeSet<BTreeSet<&str>> =
        groups(&app, "open").await.into_iter().map(|group| group.iter().map(|asset| names[asset]).collect()).collect();
    let expected: BTreeSet<BTreeSet<&str>> =
        [vec!["original", "recompressed", "resized", "stripped"], vec!["heic", "heic-jpeg"], vec!["clip", "clip-copy"]]
            .into_iter()
            .map(|group| group.into_iter().collect())
            .collect();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_crop_or_cut_made_on_a_phone_is_compared_as_shown_and_what_holds_the_original_is_kept() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (_, token) = app.device("anna").await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let d = dir.path();
    let picture = photo(d, "picture", 12, (0, 0), &[]);
    let cropped = convert(d, &picture, "cropped.jpg[Q=90]", &["crop", "100", "20", "500", "700"]);
    let sent = convert(d, &cropped, "sent.jpg[Q=60]", &["copy"]);
    let clip = video(d, "clip", 13, 3.0, 20, 640);
    let cut = reencode(d, &clip, "cut.mp4", &["-t", "1.5", "-c:v", "libx264"]);
    let sent_cut = reencode(d, &cut, "sent-cut.mp4", &["-c:v", "libx264", "-crf", "35"]);
    let edited = async |role: &str, original: &Path, edit_role: &str, edit: &Path| {
        let asset = app.upload_from_app(&token, role, role, original).await;
        assert_eq!(app.upload_from_app(&token, edit_role, role, edit).await, asset);
        super::super::derive::run(app.state(), asset).await.expect("derive");
        asset
    };
    let photos = [edited("photo", &picture, "fullSizePhoto", &cropped).await, add(&app, &anna, &sent).await];
    let clips = [edited("video", &clip, "fullSizeVideo", &cut).await, add(&app, &anna, &sent_cut).await];

    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([set(photos), set(clips)]));
    let page = app.send(request(Method::GET, "/api/duplicates").session(&anna).empty()).await.json();
    let suggested = page["groups"].as_array().expect("groups");
    for [whole, _] in [photos, clips] {
        assert!(suggested.iter().any(|group| group["assets"][0]["id"] == json!(whole)), "{whole} comes first");
    }
}

/// A visible image asset with a perceptual hash and thumbhash, for testing the grouping without media tools.
async fn hashed(app: &TestApp, session: &Session, phash: i64, captured: Option<i64>) -> Uuid {
    let asset = crate::api::asset(app, session).await;
    let thumbhash = thumbhash::rgba_to_thumb_hash(4, 3, &[120; 48]);
    app.sql(
        "UPDATE assets SET phash = ?1, thumbhash = ?2, width = 4000, height = 3000, captured_local = ?3, \
           captured_nanos = CASE WHEN ?3 IS NULL THEN NULL ELSE 0 END, \
           capture_source = CASE WHEN ?3 IS NULL THEN NULL ELSE 'local' END WHERE id = ?4",
        (phash, thumbhash, captured, asset.to_string()),
    )
    .await;
    let sha256 = format!("{:064x}", asset.as_u128());
    app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 3, 0)", [sha256.clone()]).await;
    app.sql(
        "UPDATE resources SET blob_sha256 = ?1, captured_local = a.captured_local, captured_nanos = a.captured_nanos, \
           capture_source = a.capture_source \
         FROM (SELECT * FROM assets WHERE id = ?2) AS a WHERE asset_id = ?2",
        (sha256, asset.to_string()),
    )
    .await;
    asset
}

#[tokio::test]
async fn a_corrected_time_neither_hides_nor_makes_a_suggestion() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = hashed(&app, &anna, 0, Some(1000)).await;
    let copy = hashed(&app, &anna, 1, Some(1000)).await;
    let later = hashed(&app, &anna, 2, Some(2000)).await;
    let time = |asset: Uuid, second: u8| {
        json!({
            "type": "setCaptureTime", "assetIds": [asset], "local": format!("2024-05-01T00:00:0{second}.000000000"),
        })
    };
    command(&app, &anna, &time(first, 1)).await;
    command(&app, &anna, &time(copy, 2)).await;
    command(&app, &anna, &time(later, 2)).await;

    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([first, copy])]));
}

#[tokio::test]
async fn one_users_personal_library_is_never_compared_with_anothers() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let annas = hashed(&app, &anna, 0, Some(1000)).await;
    let bens = hashed(&app, &ben, 1, Some(1000)).await;
    let annas_copy = hashed(&app, &anna, 3, Some(1000)).await;

    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([annas, annas_copy])]));
    assert!(groups(&app, "open").await.iter().all(|group| !group.contains(&bens)));
}

#[tokio::test]
async fn the_owner_hears_when_a_suggestion_comes_or_goes_and_nobody_else_does() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    hashed(&app, &anna, 0, Some(1000)).await;
    let second = hashed(&app, &anna, 1, Some(1000)).await;
    let (annas, bens) = (app.latest(&anna).await, app.latest(&ben).await);

    find(&app).await;
    assert_eq!(groups(&app, "open").await.len(), 1);
    let found = app.latest(&anna).await;
    assert!(found > annas);
    assert_eq!(*app.state().changes().borrow(), app.query_i64("SELECT value FROM sequence", []).await);

    app.sql("UPDATE assets SET phash = -1 WHERE id = ?1", [second.to_string()]).await;
    find(&app).await;
    assert!(groups(&app, "open").await.is_empty());
    assert!(app.latest(&anna).await > found, "the suggestion is gone");

    assert_eq!(app.latest(&ben).await, bens);
}

#[tokio::test]
async fn a_group_takes_only_assets_that_match_every_member() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let middle = hashed(&app, &anna, 0, None).await;
    let left = hashed(&app, &anna, 0b111, None).await;
    let right = hashed(&app, &anna, 0b111 << 8, None).await;

    find(&app).await;

    let found = groups(&app, "open").await;
    assert_eq!(found.len(), 1, "{found:?}");
    let group = found.into_iter().next().expect("a group");
    assert!(group.contains(&middle) && group.len() == 2, "left and right are 6 bits apart: {group:?}");
    assert_ne!(group.contains(&left), group.contains(&right));
}

#[tokio::test]
async fn a_resolved_group_is_not_suggested_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = hashed(&app, &anna, 0, Some(1000)).await;
    let second = hashed(&app, &anna, 1, Some(1000)).await;
    find(&app).await;
    app.sql("UPDATE duplicate_groups SET status = 'dismissed', resolved_by = ?1, resolved_at = 1", [anna.id.clone()])
        .await;

    let third = hashed(&app, &anna, 2, Some(1000)).await;
    app.sql("DELETE FROM duplicate_checks", []).await;
    find(&app).await;

    let open = groups(&app, "open").await;
    assert_eq!(open.len(), 1, "{open:?}");
    let group = open.into_iter().next().expect("a group");
    assert!(group.contains(&third) && group.len() == 2);
    assert!(!(group.contains(&first) && group.contains(&second)));
    assert_eq!(groups(&app, "dismissed").await, BTreeSet::from([set([first, second])]));
}

#[tokio::test]
async fn a_personal_asset_whose_file_the_shared_library_holds_is_offered_for_removal() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let personal = hashed(&app, &anna, 0, Some(1000)).await;
    let near = hashed(&app, &anna, 1, Some(1000)).await;
    let shared = hashed(&app, &ben, 40, None).await;
    app.sql(
        "UPDATE resources SET blob_sha256 = (SELECT blob_sha256 FROM resources WHERE asset_id = ?1) WHERE asset_id = ?2",
        [personal.to_string(), shared.to_string()],
    )
    .await;
    find(&app).await;
    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([personal, near])]), "nobody shares yet");

    shared_with(&app, &ben, &[&anna]).await;
    move_to(&app, &ben, &[shared], "shared").await;
    find(&app).await;

    let kinds = "SELECT group_concat(kind) FROM duplicate_groups WHERE status = 'open'";
    assert_eq!(app.query_text(kinds).await, "personal_copy");
    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([personal, shared])]), "the copy comes first");
    let library = "SELECT count(*) FROM duplicate_groups g JOIN libraries l ON l.id = g.library_id \
         WHERE l.kind = 'personal' AND l.owner_id = ?1";
    assert_eq!(app.query_i64(library, [anna.id.clone()]).await, 1);
}

#[tokio::test]
async fn bens_copy_is_offered_once_he_joins() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let shared = hashed(&app, &anna, 0, None).await;
    let personal = hashed(&app, &ben, 60, None).await;
    app.sql(
        "UPDATE resources SET blob_sha256 = (SELECT blob_sha256 FROM resources WHERE asset_id = ?1) WHERE asset_id = ?2",
        [shared.to_string(), personal.to_string()],
    )
    .await;
    shared_with(&app, &anna, &[]).await;
    move_to(&app, &anna, &[shared], "shared").await;
    find(&app).await;
    assert!(groups(&app, "open").await.is_empty());

    let invitation = invite(&app, &anna, &ben.id).await.json()["id"].as_str().expect("id").to_owned();
    answer(&app, &ben, &invitation, "accept").await;
    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([personal, shared])]));
}

#[tokio::test]
async fn an_asset_is_checked_again_when_its_hash_or_library_changes_and_purging_forgets_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = hashed(&app, &anna, 0, Some(1000)).await;
    let second = hashed(&app, &anna, 1, Some(1000)).await;
    find(&app).await;
    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([first, second])]));

    app.sql("UPDATE assets SET phash = -1 WHERE id = ?1", [second.to_string()]).await;
    find(&app).await;
    assert!(groups(&app, "open").await.is_empty(), "the new hash is far away");

    app.sql("UPDATE assets SET phash = 1 WHERE id = ?1", [second.to_string()]).await;
    find(&app).await;
    assert_eq!(groups(&app, "open").await.len(), 1);

    command(&app, &anna, &json!({ "type": "trash", "assetIds": [second] })).await;
    command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [second] })).await;
    assert_eq!(app.query_i64("SELECT count(*) FROM duplicate_groups", []).await, 0);
    assert_eq!(app.query_i64("SELECT count(*) FROM duplicate_checks", []).await, 1);
}

#[tokio::test]
async fn a_full_batch_queues_the_next_run() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    for index in 0..21 {
        hashed(&app, &anna, index << 20, None).await;
    }

    run_batch(app.state(), 20).await.expect("first batch");

    assert_eq!(app.query_i64(UNCHECKED, []).await, 1);
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_duplicates'", []).await, 1);
    run_batch(app.state(), 20).await.expect("second batch");
    assert_eq!(app.query_i64(UNCHECKED, []).await, 0);
}

/// Has every check of an asset from now on written down.
async fn log_checks(app: &TestApp) {
    app.sql("CREATE TABLE checked (asset_id TEXT NOT NULL)", []).await;
    for event in ["INSERT", "UPDATE"] {
        let trigger = format!(
            "CREATE TRIGGER checked_{event} AFTER {event} ON duplicate_checks \
             BEGIN INSERT INTO checked VALUES (new.asset_id); END"
        );
        app.store().write(move |tx| Ok::<_, Error>(tx.execute_batch(&trigger)?)).await.expect("trigger");
    }
}

async fn search(app: &TestApp) -> Search {
    app.store()
        .read(|conn| Ok::<_, Error>(Search::new(crate::db::duplicates::unchecked(conn, 200)?)))
        .await
        .expect("batch")
}

/// What the search finds next, not checked yet.
async fn next(app: &TestApp, mut search: Search) -> (Search, Vec<super::Found>) {
    app.store()
        .read(move |conn| {
            let found = search.next(conn)?;
            Ok::<_, Error>((search, found))
        })
        .await
        .expect("search")
}

#[tokio::test]
async fn many_that_look_alike_are_grouped_by_twelve_and_only_a_group_is_proposed_for_each() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut pages = Vec::new();
    for _ in 0..125 {
        pages.push(hashed(&app, &anna, 0, None).await);
    }
    log_checks(&app).await;

    let (_, found) = next(&app, search(&app).await).await;
    assert_eq!(found[0].partners, pages[1..12], "the oldest of those as near");
    find(&app).await;

    let found = groups(&app, "open").await;
    let expected: BTreeSet<BTreeSet<Uuid>> = pages.chunks(12).map(|group| group.iter().copied().collect()).collect();
    assert_eq!(found, expected);
    assert_eq!(app.query_i64("SELECT count(*) FROM checked", []).await, 125);

    app.sql("DELETE FROM duplicate_members", []).await;
    app.sql("DELETE FROM duplicate_groups", []).await;
    app.sql("DELETE FROM duplicate_checks", []).await;
    find(&app).await;
    assert_eq!(groups(&app, "open").await, expected, "the same again");
}

#[tokio::test]
async fn assets_are_found_at_once_until_one_depends_on_those_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = hashed(&app, &anna, 0, None).await;
    let second = hashed(&app, &anna, -1, None).await;
    let frames = [hashed(&app, &anna, 0xFFFF, None).await, hashed(&app, &anna, 0xFFFF, None).await];
    app.sql("UPDATE assets SET burst_id = 'burst' WHERE phash = 0xFFFF", []).await;
    // Near the first, but not its copy.
    let near = hashed(&app, &anna, 0b1110, None).await;
    let copy = hashed(&app, &anna, 0b11_0000, None).await;
    let other_copy = hashed(&app, &anna, -2, None).await;
    let assets = |found: &[super::Found]| found.iter().map(|found| found.unchecked.asset).collect::<Vec<_>>();

    let (search, found) = next(&app, search(&app).await).await;
    assert_eq!(assets(&found), [first, second, frames[0], frames[1]]);
    check(app.state(), found).await.expect("check");
    let (search, found) = next(&app, search).await;
    assert_eq!(assets(&found), [near, copy, other_copy]);
    check(app.state(), found).await.expect("check");

    assert!(next(&app, search).await.1.is_empty());
    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([first, copy]), set([second, other_copy])]));
}

#[tokio::test]
async fn full_groups_are_passed_over_for_what_is_less_near() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    for _ in 0..24 {
        hashed(&app, &anna, 0, None).await;
    }
    find(&app).await;
    let mut expected = groups(&app, "open").await;
    assert_eq!(expected.iter().map(BTreeSet::len).collect::<Vec<_>>(), [12; 2]);

    let late = hashed(&app, &anna, 0, None).await;
    let near = hashed(&app, &anna, 1, None).await;
    find(&app).await;

    expected.insert(set([late, near]));
    assert_eq!(groups(&app, "open").await, expected);
}

#[tokio::test]
async fn a_full_group_takes_another_once_one_of_it_is_in_the_trash() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut pages = BTreeSet::new();
    for _ in 0..12 {
        pages.insert(hashed(&app, &anna, 0, None).await);
    }
    find(&app).await;

    let trashed = pages.first().copied().expect("a page");
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;
    pages.insert(hashed(&app, &anna, 0, None).await);
    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([pages]));
}

#[tokio::test]
async fn a_full_group_that_one_leaves_takes_another_in_the_same_run() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut pages = BTreeSet::new();
    for _ in 0..12 {
        pages.insert(hashed(&app, &anna, 0, None).await);
    }
    find(&app).await;
    assert_eq!(groups(&app, "open").await, BTreeSet::from([pages.clone()]));

    let first = pages.pop_first().expect("a page");
    app.sql("UPDATE assets SET phash = -1 WHERE id = ?1", [first.to_string()]).await;
    pages.insert(hashed(&app, &anna, 0, None).await);
    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([pages]));
}

/// What was found is a proposal: whatever happens to an asset before it is written down counts.
#[tokio::test]
async fn what_changed_since_the_search_is_not_suggested() {
    const OPEN: &str = "INSERT INTO duplicate_groups (id, library_id, kind, status, created_at) \
         SELECT '00000000-0000-0000-0000-000000000000', library_id, 'similar', 'open', 0 FROM assets WHERE id = ?1";
    const DISMISSED: &str = "INSERT INTO duplicate_groups \
         (id, library_id, kind, status, resolved_by, resolved_at, created_at) \
         SELECT '00000000-0000-0000-0000-000000000000', library_id, 'similar', 'dismissed', contributor_id, 1, 0 \
         FROM assets WHERE id = ?1";
    const MEMBER: &str =
        "INSERT INTO duplicate_members (group_id, asset_id) VALUES ('00000000-0000-0000-0000-000000000000', ?1)";
    for change in ["trashed", "purged", "moved", "another hash", "dismissed together", "in another group"] {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let first = hashed(&app, &anna, 0, Some(1000)).await;
        let copy = hashed(&app, &anna, 1, Some(1000)).await;
        // Near the copy alone.
        let far = hashed(&app, &anna, 0b1111_0001, Some(1000)).await;
        let (_, found) = next(&app, search(&app).await).await;
        assert_eq!(
            found.last().map(|found| (found.unchecked.asset, found.partners.clone())),
            Some((first, vec![copy]))
        );

        let trash = json!({ "type": "trash", "assetIds": [copy] });
        match change {
            "trashed" => _ = command(&app, &anna, &trash).await,
            "purged" => {
                command(&app, &anna, &trash).await;
                command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [copy] })).await;
            }
            "moved" => {
                shared_with(&app, &ben, &[&anna]).await;
                move_to(&app, &anna, &[copy], "shared").await;
            }
            "another hash" => app.sql("UPDATE assets SET phash = -1 WHERE id = ?1", [copy.to_string()]).await,
            "dismissed together" => {
                app.sql(DISMISSED, [first.to_string()]).await;
                app.sql(MEMBER, [first.to_string()]).await;
                app.sql(MEMBER, [copy.to_string()]).await;
            }
            _ => {
                app.sql(OPEN, [far.to_string()]).await;
                app.sql(MEMBER, [far.to_string()]).await;
                app.sql(MEMBER, [copy.to_string()]).await;
            }
        }
        let before = groups(&app, "open").await;
        check(app.state(), found).await.expect("check");

        assert_eq!(groups(&app, "open").await, before, "{change}");
        let checked = "SELECT count(*) FROM duplicate_checks WHERE asset_id = ?1";
        assert_eq!(app.query_i64(checked, [first.to_string()]).await, 0, "{change}: another may go with it instead");
    }
}

#[tokio::test]
async fn what_goes_with_an_asset_instead_is_found_by_the_run_queued_for_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let alone = hashed(&app, &anna, -1, None).await;
    let first = hashed(&app, &anna, 0, None).await;
    let near = hashed(&app, &anna, 0b1, None).await;
    // Goes with the first, but not with the near one.
    let instead = hashed(&app, &anna, 0b1110, None).await;
    // The one alone is checked after what goes with the first is found and before that is written down.
    let trigger = format!(
        "CREATE TRIGGER gone AFTER INSERT ON duplicate_checks WHEN new.asset_id = '{alone}' \
         BEGIN UPDATE assets SET trashed_at = 1, trashed_by = '{}' WHERE id = '{near}'; END",
        anna.id
    );
    app.store().write(move |tx| Ok::<_, Error>(tx.execute_batch(&trigger)?)).await.expect("trigger");

    run(app.state()).await.expect("run");
    assert_eq!(app.query_i64(UNCHECKED, []).await, 1, "the first is left");
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_duplicates'", []).await, 1);
    run(app.state()).await.expect("run");

    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([first, instead])]));
    assert_eq!(app.query_i64(UNCHECKED, []).await, 0);
}

/// Checking an asset against all others in one transaction is what the search has to come to.
#[tokio::test]
async fn the_search_groups_as_comparing_with_every_other_asset_does() {
    let (searched, compared) = (TestApp::new(), TestApp::new());
    let mut results = Vec::new();
    for (app, by_search) in [(&searched, true), (&compared, false)] {
        let anna = app.sign_up("anna", false).await;
        let mut assets = Vec::new();
        // Up to six bits apart, half of them without a time: many match some of the others alone.
        for index in 0..150_i64 {
            let phash = (index * index * 7 + index * 3) % 64;
            assets.push(hashed(app, &anna, phash, (index % 2 == 0).then_some(1000 + index % 3)).await);
        }
        let mut rounds = Vec::new();
        for round in 0..3 {
            for asset in assets.iter().skip(round).step_by(7).take(round * 20) {
                app.sql("UPDATE assets SET phash = (phash * 5 + 1) % 64 WHERE id = ?1", [asset.to_string()]).await;
            }
            if by_search {
                find(app).await;
            } else {
                compare_with_all(app, assets.clone()).await;
            }
            let found = groups(app, "open").await;
            let places = |group: &BTreeSet<Uuid>| -> Vec<usize> {
                (0..assets.len()).filter(|&place| group.contains(&assets[place])).collect()
            };
            rounds.push(found.iter().map(places).collect::<BTreeSet<_>>());
        }
        results.push(rounds);
    }

    assert!(results[0].iter().all(|round| round.len() > 10), "{results:?}");
    assert_eq!(results[0], results[1]);
}

async fn compare_with_all(app: &TestApp, assets: Vec<Uuid>) {
    app.store()
        .write(move |tx| {
            for unchecked in crate::db::duplicates::unchecked(tx, 200)? {
                crate::db::duplicates::check(tx, &unchecked, &assets, 0)?;
            }
            // More were offered than fit together, so none counts as checked.
            tx.execute(
                "INSERT INTO duplicate_checks (asset_id, phash, library_id, checked_at) \
                 SELECT id, phash, library_id, 0 FROM assets WHERE true \
                 ON CONFLICT (asset_id) DO UPDATE SET phash = excluded.phash",
                [],
            )?;
            Ok::<_, Error>(())
        })
        .await
        .expect("compared");
}

#[tokio::test]
async fn a_photo_whose_group_lost_one_to_a_personal_copy_in_the_same_run_is_joined() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &ben, &[&anna]).await;
    let mut pages = BTreeSet::new();
    for _ in 0..12 {
        pages.insert(hashed(&app, &anna, 0, None).await);
    }
    find(&app).await;

    let personal = pages.pop_first().expect("a page");
    let shared = hashed(&app, &ben, 40, None).await;
    move_to(&app, &ben, &[shared], "shared").await;
    app.sql(
        "UPDATE resources SET blob_sha256 = (SELECT blob_sha256 FROM resources WHERE asset_id = ?1) WHERE asset_id = ?2",
        [personal.to_string(), shared.to_string()],
    )
    .await;
    pages.insert(hashed(&app, &anna, 0, None).await);
    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([pages, set([personal, shared])]));
}

#[tokio::test]
async fn an_asset_leaves_its_group_before_it_is_grouped_anew() {
    // With a third in the trash the group stays without it, and the mate in it.
    for with_third in [false, true] {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let other = hashed(&app, &anna, -1, None).await;
        let asset = hashed(&app, &anna, 0, None).await;
        let mate = hashed(&app, &anna, 0b111, None).await;
        let third = if with_third { Some(hashed(&app, &anna, 0b1, None).await) } else { None };
        find(&app).await;
        if let Some(third) = third {
            command(&app, &anna, &json!({ "type": "trash", "assetIds": [third] })).await;
        }

        // Near the mate, but not the asset as it was; checked already.
        app.sql("UPDATE assets SET phash = 0x307 WHERE id = ?1", [other.to_string()]).await;
        app.sql("UPDATE duplicate_checks SET phash = 0x307 WHERE asset_id = ?1", [other.to_string()]).await;
        app.sql("UPDATE assets SET phash = 0x107 WHERE id = ?1", [asset.to_string()]).await;
        run(app.state()).await.expect("run");

        assert_eq!(app.query_i64(UNCHECKED, []).await, 0);
        let together = if with_third { set([asset, other]) } else { set([asset, other, mate]) };
        let found = groups(&app, "open").await;
        assert!(found.contains(&together), "{with_third}: {found:?}");
    }
}

#[tokio::test]
async fn a_personal_asset_whose_copy_is_gone_goes_with_another_checked_in_the_same_run() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &ben, &[&anna]).await;
    let personal = hashed(&app, &anna, 0, None).await;
    let near = hashed(&app, &anna, -1, None).await;
    let left = hashed(&app, &anna, -1, None).await;
    let shared = hashed(&app, &ben, 40, None).await;
    move_to(&app, &ben, &[shared], "shared").await;
    app.sql(
        "UPDATE resources SET blob_sha256 = (SELECT blob_sha256 FROM resources WHERE asset_id = ?1) WHERE asset_id = ?2",
        [personal.to_string(), shared.to_string()],
    )
    .await;
    find(&app).await;
    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([personal, shared]), set([near, left])]));

    command(&app, &ben, &json!({ "type": "trash", "assetIds": [shared] })).await;
    app.sql("DELETE FROM duplicate_checks WHERE asset_id = ?1", [personal.to_string()]).await;
    app.sql("UPDATE assets SET phash = 0 WHERE id = ?1", [near.to_string()]).await;
    find(&app).await;

    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([personal, near])]));
}

#[tokio::test]
async fn a_run_that_checked_none_does_not_queue_itself_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = hashed(&app, &anna, 0, None).await;
    let mate = hashed(&app, &anna, 0, None).await;
    find(&app).await;
    let trigger = format!(
        "CREATE TRIGGER gone AFTER DELETE ON duplicate_members WHEN old.asset_id = '{asset}' \
         BEGIN UPDATE assets SET trashed_at = 1, trashed_by = '{}' WHERE id = '{mate}'; END",
        anna.id
    );
    app.store().write(move |tx| Ok::<_, Error>(tx.execute_batch(&trigger)?)).await.expect("trigger");
    app.sql("DELETE FROM duplicate_checks WHERE asset_id = ?1", [asset.to_string()]).await;
    app.sql("DELETE FROM jobs WHERE kind = 'find_duplicates'", []).await;

    run(app.state()).await.expect("run");

    assert_eq!(app.query_i64(UNCHECKED, []).await, 1);
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_duplicates'", []).await, 0);
}

#[tokio::test]
async fn an_asset_that_changed_since_the_search_is_left_for_the_next_run() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = hashed(&app, &anna, 0, Some(1000)).await;
    let copy = hashed(&app, &anna, 1, Some(1000)).await;
    let other = hashed(&app, &anna, 1 << 40, Some(2000)).await;
    let (_, found) = next(&app, search(&app).await).await;

    app.sql("UPDATE assets SET phash = 1 << 40, captured_local = 2000 WHERE id = ?1", [first.to_string()]).await;
    app.sql("UPDATE resources SET captured_local = 2000 WHERE asset_id = ?1", [first.to_string()]).await;
    let late = hashed(&app, &anna, 3, Some(1000)).await;
    check(app.state(), found).await.expect("check");
    assert!(groups(&app, "open").await.is_empty());
    assert_eq!(app.query_i64("SELECT count(*) FROM duplicate_checks", []).await, 0);

    find(&app).await;
    assert_eq!(groups(&app, "open").await, BTreeSet::from([set([first, other]), set([copy, late])]));
}

#[tokio::test]
async fn an_interrupted_run_is_gone_on_with_and_checks_each_asset_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (mut pairs, mut assets) = (BTreeSet::new(), 0);
    for index in 0..6 {
        let phash = index << 20;
        let photo = hashed(&app, &anna, phash, Some(1000 * index)).await;
        hashed(&app, &anna, !phash, Some(1000 * index + 1)).await;
        pairs.insert(set([photo, hashed(&app, &anna, phash + 1, Some(1000 * index)).await]));
        assets += 3;
    }
    log_checks(&app).await;

    let mut search = search(&app).await;
    for _ in 0..4 {
        let (searched, found) = next(&app, search).await;
        search = searched;
        check(app.state(), found).await.expect("check");
    }
    // Found, but the server stops before that is written down.
    let _ = next(&app, search).await;
    let checked = app.query_i64("SELECT count(*) FROM checked", []).await;
    assert!(checked > 0 && checked < assets, "{checked}");

    find(&app).await;

    assert_eq!(groups(&app, "open").await, pairs);
    assert_eq!(app.query_i64("SELECT count(*) FROM checked", []).await, assets);
    assert_eq!(app.query_i64("SELECT count(DISTINCT asset_id) FROM checked", []).await, assets);
}
