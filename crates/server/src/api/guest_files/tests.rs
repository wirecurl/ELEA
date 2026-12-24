//! What the owner does with the files of guests.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_members::tests::share;
use crate::api::commands::tests::command;
use crate::api::guest_uploads::tests::{Party, decide, picture};
use crate::testing::{TestApp, TestResponse, fixtures, request};

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

async fn album_of(party: &Party) -> Vec<Value> {
    let uri = format!("/api/albums/{}/assets", party.album);
    let page = party.app.send(request(Method::GET, &uri).session(&party.anna).empty()).await.json();
    page["items"].as_array().expect("items").iter().map(|item| item["asset"]["id"].clone()).collect()
}

async fn get(party: &Party, uri: &str) -> TestResponse {
    party.app.send(request(Method::GET, uri).session(&party.anna).empty()).await
}

async fn notices(party: &Party) -> Value {
    get(party, "/api/me/notices").await.json()["guests"].clone()
}

#[tokio::test]
async fn what_is_taken_in_is_a_photo_of_the_owner_in_the_album() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    for media in ["thumbnail", "preview"] {
        let response = get(&party, &format!("/api/guest-files/{file}/{media}")).await;
        assert_eq!((response.status, &response.body[..2]), (StatusCode::OK, &[0xff, 0xd8][..]), "{media}");
        assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
    }
    let latest = party.app.latest(&party.anna).await;

    let taken = party.decide("accept", &[file]).await;

    assert_eq!(taken.status, StatusCode::OK, "{:?}", taken.body);
    let asset = taken.json()["assetIds"][0].clone();
    assert_eq!(album_of(&party).await, std::slice::from_ref(&asset));
    let id = asset.as_str().expect("an id");
    let shown = get(&party, &format!("/api/assets/{id}")).await.json();
    let personal = party.app.query_text("SELECT id FROM libraries WHERE kind = 'personal'").await;
    assert_eq!(
        (&shown["guestName"], &shown["contributor"]["name"], &shown["libraryId"]),
        (&json!("Ben"), &json!("anna"), &json!(personal))
    );
    assert_eq!(shown["resources"][0]["originalFilename"], "IMG_1.jpg");
    assert!(party.app.latest(&party.anna).await > latest, "her other clients hear of it");
    let files = party.files("waiting").await;
    assert_eq!((&files["waiting"], &files["files"], &files["batches"]), (&json!(0), &json!([]), &json!([])));
    assert!(!party.app.state().storage().guest_path(file).exists());
    assert!(!party.app.state().derived().guest_dir(file).exists());
    assert_eq!(notices(&party).await, json!([]), "nothing is left to decide");
    let again = party.decide("accept", &[file]).await;
    assert_eq!(error(&again), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()));
}

#[tokio::test]
async fn a_file_is_taken_in_only_once_it_was_looked_into() {
    let party = Party::new().await;
    let ready = party.sent(0).await;
    party.send(&party.batch("Carla").await, "b.jpg", picture(90)).await;
    let files = party.files("waiting").await;
    let file = files["files"].as_array().expect("files").iter().find(|file| file["filename"] == "b.jpg").expect("sent");
    let checking: Uuid = file["id"].as_str().expect("an id").parse().expect("an id");
    assert_eq!((&file["state"], &file["kind"]), (&json!("checking"), &Value::Null));

    let taken = party.decide("accept", &[ready, checking]).await;

    assert_eq!(error(&taken), (StatusCode::CONFLICT, "guest_files_not_ready".to_owned()));
    assert_eq!(party.app.query_i64("SELECT count(*) FROM assets", []).await, 0, "none of them");
    let preview = get(&party, &format!("/api/guest-files/{checking}/preview")).await;
    assert_eq!(error(&preview), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()));
    party.check().await;
    assert_eq!(party.decide("accept", &[ready, checking]).await.status, StatusCode::OK);
}

#[tokio::test]
async fn one_refused_while_it_is_looked_into_stays_refused_and_tells_nobody() {
    let party = Party::new().await;
    party.send(&party.batch("Ben").await, "a.jpg", picture(0)).await;
    let id: Uuid = party.app.query_text("SELECT id FROM guest_files").await.parse().expect("an id");
    assert_eq!(party.decide("refuse", &[id]).await.status, StatusCode::NO_CONTENT);

    party.check().await;

    assert_eq!(party.files("waiting").await["waiting"], 0);
    assert_eq!(party.files("refused").await["files"][0]["state"], "ready");
    assert_eq!(notices(&party).await, json!([]));
}

#[tokio::test]
async fn files_are_taken_in_on_a_full_disk() {
    let free = Arc::new(AtomicU64::new(500 << 30));
    let party = Party::on(TestApp::with_free_space(Arc::clone(&free)), "add").await;
    let file = party.sent(0).await;
    free.store(0, Ordering::SeqCst);

    let taken = party.decide("accept", &[file]).await;

    assert_eq!(taken.status, StatusCode::OK, "it only changes its place: {:?}", taken.body);
}

#[tokio::test]
async fn refusing_can_be_undone_until_it_is_final() {
    let party = Party::new().await;
    let file = party.sent(0).await;

    assert_eq!(party.decide("refuse", &[file]).await.status, StatusCode::NO_CONTENT);
    let (waiting, refused) = (party.files("waiting").await, party.files("refused").await);
    assert_eq!((&waiting["files"], &waiting["refused"]), (&json!([]), &json!(1)));
    let (at, gone) = (&refused["files"][0]["refusedAt"], &refused["files"][0]["deletedAt"]);
    let parse = |time: &Value| {
        let format = &time::format_description::well_known::Rfc3339;
        time::OffsetDateTime::parse(time.as_str().expect("a time"), format).expect("a time")
    };
    assert_eq!(parse(gone) - parse(at), time::Duration::days(7));
    for what in ["accept", "refuse"] {
        assert_eq!(party.decide(what, &[file]).await.status, StatusCode::NOT_FOUND, "{what}");
    }
    assert_eq!(party.decide("restore", &[file]).await.status, StatusCode::NO_CONTENT);
    assert_eq!(party.files("waiting").await["waiting"], 1);
    let early = party.decide("delete", &[file]).await;
    assert_eq!(error(&early), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()), "refuse it first");

    party.decide("refuse", &[file]).await;
    assert_eq!(party.decide("delete", &[file]).await.status, StatusCode::NO_CONTENT);

    assert!(!party.app.state().storage().guest_path(file).exists());
    assert!(!party.app.state().derived().guest_dir(file).exists());
    assert_eq!(party.decide("restore", &[file]).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        party.app.query_i64("SELECT count(*) FROM guest_files WHERE metadata IS NULL AND sha256 IS NULL", []).await,
        1,
        "nothing of what was in it"
    );
}

#[tokio::test]
async fn a_decision_is_about_one_to_500_files_and_all_or_none() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    let many: Vec<Uuid> = (0..501).map(|_| Uuid::now_v7()).collect();

    for what in ["accept", "refuse", "restore", "delete"] {
        for files in [&[][..], &many] {
            let response = party.decide(what, files).await;
            assert_eq!(error(&response), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()), "{what}");
        }
    }
    assert_eq!(party.decide("refuse", &[file, Uuid::now_v7()]).await.status, StatusCode::NOT_FOUND);
    assert_eq!(party.files("waiting").await["waiting"], 1);
    assert_eq!(party.decide("refuse", &[file, file]).await.status, StatusCode::NO_CONTENT, "twice is once");
}

#[tokio::test]
async fn what_the_owner_has_already_is_marked_and_not_added_again() {
    let party = Party::new().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let own = party.app.upload(&party.anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
    let ben = party.app.sign_up("ben", false).await;
    party.app.upload(&ben, "photo", &fixtures::picture(dir.path(), "b.jpg", 90)).await;
    crate::jobs::run_now(party.app.state(), crate::jobs::Job::Derive(crate::jobs::Derive { asset: own }))
        .await
        .expect("derived");
    let smaller = {
        let path = dir.path().join("small.jpg");
        let status = std::process::Command::new("vips")
            .args(["thumbnail".as_ref(), dir.path().join("a.jpg").as_os_str(), path.as_os_str(), "240".as_ref()])
            .status()
            .expect("vips");
        assert!(status.success());
        std::fs::read(path).expect("a smaller one")
    };
    let batch = party.batch("Ben").await;
    for bytes in [picture(0), smaller, picture(90)] {
        party.send(&batch, "a.jpg", bytes).await;
    }
    party.check().await;

    let files = party.files("waiting").await;
    let duplicates: Vec<&Value> = (0..3).map(|index| &files["files"][index]["duplicate"]).collect();
    assert_eq!(duplicates[0], &json!({ "assetId": own, "exact": true, "trashed": false }));
    assert_eq!(duplicates[1], &json!({ "assetId": own, "exact": false, "trashed": false }));
    assert_eq!(duplicates[2], &Value::Null, "that somebody else has it is not told");

    command(&party.app, &party.anna, &json!({ "type": "trash", "assetIds": [own] })).await;
    assert_eq!(party.files("waiting").await["files"][0]["duplicate"]["trashed"], true);
    let same: Uuid = files["files"][0]["id"].as_str().expect("an id").parse().expect("an id");
    let taken = party.decide("accept", &[same]).await;
    assert_eq!(taken.json()["assetIds"], json!([own]));
    assert_eq!(album_of(&party).await, [json!(own)], "it came back from the trash");
    assert_eq!(get(&party, &format!("/api/assets/{own}")).await.json()["guestName"], Value::Null, "still her own");
}

#[tokio::test]
async fn a_guests_file_never_joins_a_photo_of_the_owner() {
    let party = Party::new().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let tags =
        ["-Make=Nikon", "-Model=Z 6", "-SerialNumber=1", "-DateTimeOriginal=2024:05:01 12:00:00", "-ImageNumber=7"];
    let raw = fixtures::raw(dir.path(), "a.dng", 0, &tags);
    party.app.ingest(&party.anna.id, &raw, elea_protocol::ResourceRole::Photo, "DSC_7.dng").await;
    let jpeg = fixtures::picture(dir.path(), "a.jpg", 0);
    fixtures::tag(&jpeg, &tags);
    let batch = party.batch("Ben").await;
    party.send(&batch, "DSC_7.jpg", std::fs::read(&jpeg).expect("a photo")).await;
    party.check().await;
    let file: Uuid = party.app.query_text("SELECT id FROM guest_files").await.parse().expect("an id");

    party.decide("accept", &[file]).await;

    assert_eq!(party.app.query_i64("SELECT count(*) FROM assets", []).await, 2, "her RAW stays alone");
    let again = fixtures::picture(dir.path(), "b.jpg", 90);
    fixtures::tag(
        &again,
        &["-Make=Nikon", "-Model=Z 6", "-SerialNumber=1", "-DateTimeOriginal=2024:05:01 13:00:00", "-ImageNumber=8"],
    );
    party.send(&batch, "DSC_8.jpg", std::fs::read(&again).expect("a photo")).await;
    party.check().await;
    let file: Uuid = party.app.query_text("SELECT max(id) FROM guest_files").await.parse().expect("an id");
    party.decide("accept", &[file]).await;
    let raw = fixtures::raw(
        dir.path(),
        "b.dng",
        90,
        &["-Make=Nikon", "-Model=Z 6", "-SerialNumber=1", "-DateTimeOriginal=2024:05:01 13:00:00", "-ImageNumber=8"],
    );
    party.app.ingest(&party.anna.id, &raw, elea_protocol::ResourceRole::Photo, "DSC_8.dng").await;
    assert_eq!(
        party.app.query_i64("SELECT count(*) FROM assets", []).await,
        4,
        "nor does a later one join the guest's"
    );
}

#[tokio::test]
async fn files_outlive_their_link_and_album() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    command(&party.app, &party.anna, &json!({ "type": "deleteAlbum", "albumId": party.album })).await;

    let batch = party.files("waiting").await["batches"][0].clone();
    assert_eq!((&batch["album"], &batch["linkLabel"]), (&Value::Null, &json!("Wedding")));
    let taken = party.decide("accept", &[file]).await;

    assert_eq!(taken.status, StatusCode::OK, "{:?}", taken.body);
    assert_eq!(party.app.query_i64("SELECT count(*) FROM assets", []).await, 1);
}

#[tokio::test]
async fn a_video_is_shown_as_it_came_and_taken_in() {
    let party = Party::new().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let bytes = std::fs::read(fixtures::video(dir.path(), "a.mp4")).expect("a video");
    party.send(&party.batch("Ben").await, "a.mp4", bytes.clone()).await;
    party.check().await;
    let files = party.files("waiting").await;
    let file: Uuid = files["files"][0]["id"].as_str().expect("an id").parse().expect("an id");
    assert_eq!((&files["files"][0]["kind"], &files["files"][0]["durationMs"]), (&json!("video"), &json!(2000)));

    let uri = format!("/api/guest-files/{file}/video");
    let part = party.app.send(request(Method::GET, &uri).session(&party.anna).header("Range", "bytes=0-9").empty());
    let part = part.await;
    assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &bytes[..10]));
    assert_eq!(part.headers[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(part.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(part.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
    let photo = party.sent(0).await;
    let none = get(&party, &format!("/api/guest-files/{photo}/video")).await;
    assert_eq!(error(&none), (StatusCode::NOT_FOUND, "video_not_found".to_owned()));

    let taken = party.decide("accept", &[file]).await.json();
    let asset = get(&party, &format!("/api/assets/{}", taken["assetIds"][0].as_str().expect("an id"))).await.json();
    assert_eq!((&asset["kind"], &asset["guestName"]), (&json!("video"), &json!("Ben")));
}

#[tokio::test]
async fn a_lost_thumbnail_is_made_again_without_another_notice() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    let before = notices(&party).await;
    std::fs::remove_dir_all(party.app.state().derived().guest_dir(file)).expect("lost");
    let uri = format!("/api/guest-files/{file}/thumbnail");

    assert_eq!(error(&get(&party, &uri).await), (StatusCode::NOT_FOUND, "not_ready".to_owned()));
    party.check().await;

    assert_eq!(get(&party, &uri).await.status, StatusCode::OK);
    assert_eq!(notices(&party).await, before);
}

#[tokio::test]
async fn one_notice_tells_of_a_burst_and_goes_when_all_is_decided() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    for seed in [0, 60] {
        party.send(&batch, "a.jpg", picture(seed)).await;
    }
    party.check().await;
    let told = notices(&party).await;
    assert_eq!(told.as_array().map(Vec::len), Some(1), "{told}");
    assert_eq!(
        (&told[0]["count"], &told[0]["guestName"], &told[0]["others"], &told[0]["album"], &told[0]["expiresAt"]),
        (&json!(2), &json!("Ben"), &json!(false), &json!("Summer"), &Value::Null)
    );
    assert_eq!(told[0]["seenAt"], Value::Null);

    let seen = request(Method::POST, "/api/me/notices/seen").session(&party.anna);
    let seen = party.app.send(seen.json(&json!({ "noticeIds": [told[0]["id"]] }))).await;
    assert_eq!(seen.status, StatusCode::NO_CONTENT, "{:?}", seen.body);
    party.send(&party.batch("Carla").await, "b.jpg", picture(120)).await;
    party.check().await;
    let told = notices(&party).await;
    assert_eq!(
        (told.as_array().map(Vec::len), &told[0]["count"], &told[0]["others"]),
        (Some(1), &json!(3), &json!(true))
    );
    assert_ne!(told[0]["seenAt"], Value::Null, "the same burst does not ring again");
    party.app.sql("UPDATE guest_notices SET seen_at = seen_at - 3601", []).await;
    party.send(&batch, "c.jpg", picture(180)).await;
    party.check().await;
    let told = notices(&party).await;
    assert_eq!((told.as_array().map(Vec::len), &told[0]["count"]), (Some(2), &json!(1)), "hours later it does");

    let files = party.files("waiting").await;
    let ids: Vec<Uuid> = files["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| file["id"].as_str().expect("id").parse().expect("id"))
        .collect();
    assert_eq!(party.decide("refuse", &ids).await.status, StatusCode::NO_CONTENT);
    assert_eq!(notices(&party).await, json!([]));
    let ben = party.app.sign_up("ben", false).await;
    assert_eq!(decide(&party.app, &ben, "restore", &ids).await.status, StatusCode::NOT_FOUND);
}

/// The ids of the files that wait, in the order they came in.
async fn waiting(party: &Party) -> Vec<Uuid> {
    let files = party.files("waiting").await;
    let mut ids: Vec<Uuid> = files["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| file["id"].as_str().expect("an id").parse().expect("an id"))
        .collect();
    ids.sort_unstable();
    ids
}

async fn refuse_and_restore(party: &Party, files: &[Uuid]) {
    for what in ["refuse", "restore"] {
        assert_eq!(party.decide(what, files).await.status, StatusCode::NO_CONTENT, "{what}");
    }
}

#[tokio::test]
async fn what_the_owner_takes_back_is_no_news() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    let mut cut = picture(60);
    cut.truncate(200);
    for bytes in [picture(0), cut] {
        party.send(&batch, "a.jpg", bytes).await;
    }
    refuse_and_restore(&party, &waiting(&party).await).await;

    party.check().await;

    let files = party.files("waiting").await;
    assert_eq!(
        (&files["files"][0]["state"], &files["files"][1]["state"]),
        (&json!("ready"), &json!("unreadable")),
        "they are looked into after all"
    );
    assert_eq!(notices(&party).await, json!([]));

    party.send(&batch, "b.jpg", picture(90)).await;
    party.check().await;
    let told = notices(&party).await;
    assert_eq!((told.as_array().map(Vec::len), &told[0]["count"]), (Some(1), &json!(1)), "what the guest adds is");
}

#[tokio::test]
async fn an_unread_notice_counts_what_comes_and_not_what_is_taken_back() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    for seed in [0, 30] {
        party.send(&batch, "a.jpg", picture(seed)).await;
    }
    party.check().await;
    let before = notices(&party).await;
    for seed in [60, 90] {
        party.send(&batch, "b.jpg", picture(seed)).await;
    }
    let files = waiting(&party).await;
    let (counted, unchecked) = (files[0], files[2]);

    refuse_and_restore(&party, &[counted, unchecked]).await;
    assert_eq!(notices(&party).await, before);
    party.send(&batch, "c.jpg", picture(120)).await;
    party.check().await;

    let told = notices(&party).await;
    assert_eq!(told.as_array().map(Vec::len), Some(1), "{told}");
    assert_eq!((&told[0]["id"], &told[0]["seenAt"]), (&before[0]["id"], &Value::Null));
    assert_eq!(told[0]["count"], 4, "the two before and the two the owner had not decided about");
    assert_eq!(party.files("waiting").await["waiting"], 5);
}

#[tokio::test]
async fn nobody_else_in_the_album_takes_files_back() {
    let party = Party::new().await;
    let ben = party.app.sign_up("ben", false).await;
    share(&party.app, &party.anna, party.album, &ben, "contributor").await;
    party.sent(0).await;
    party.send(&party.batch("Carla").await, "b.jpg", picture(90)).await;
    let files = waiting(&party).await;
    let before = notices(&party).await;
    party.decide("refuse", &files[1..]).await;

    let restored = decide(&party.app, &ben, "restore", &files[1..]).await;

    assert_eq!(error(&restored), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()));
    party.check().await;
    assert_eq!((party.files("refused").await["refused"].clone(), notices(&party).await), (json!(1), before));
    let bens = party.app.send(request(Method::GET, "/api/me/notices").session(&ben).empty()).await.json();
    assert_eq!(bens["guests"], json!([]));
}
