//! What becomes of files over time, and what brings rows and files back together.

use std::time::{Duration, SystemTime};

use axum::http::{Method, StatusCode};
use serde_json::json;
use uuid::Uuid;

use super::{take_in, tidy};
use crate::api::{Party, picture};
use crate::testing::{TestApp, request};

const DAY: i64 = 24 * 60 * 60;

/// Lets `days` pass for everything about guests.
async fn pass(app: &TestApp, days: i64) {
    app.sql(
        "UPDATE guest_batches SET created_at = created_at - ?1, counted_from = counted_from - ?1, \
           warned_at = warned_at - ?1",
        [days * DAY],
    )
    .await;
    app.sql(
        "UPDATE guest_files SET created_at = created_at - ?1, changed_at = changed_at - ?1, \
           completed_at = completed_at - ?1, refused_at = refused_at - ?1",
        [days * DAY],
    )
    .await;
    tidy(app.state()).await.expect("tidied");
}

async fn expiring(party: &Party) -> usize {
    let page = party.app.send(request(Method::GET, "/api/me/notices").session(&party.anna).empty()).await.json();
    let guests = page["guests"].as_array().expect("notices").clone();
    guests.iter().filter(|notice| !notice["expiresAt"].is_null()).count()
}

fn on_disk(party: &Party) -> usize {
    std::fs::read_dir(party.app.state().storage().guests_dir()).expect("guests").count()
}

#[tokio::test]
async fn undecided_files_go_after_60_days_and_a_week_after_a_notice() {
    let party = Party::new().await;
    party.sent(0).await;

    pass(&party.app, 52).await;
    assert_eq!((expiring(&party).await, on_disk(&party)), (0, 1));
    pass(&party.app, 1).await;
    assert_eq!((expiring(&party).await, on_disk(&party)), (1, 1), "a week before");
    pass(&party.app, 6).await;
    assert_eq!((expiring(&party).await, on_disk(&party)), (1, 1), "told once");
    pass(&party.app, 1).await;

    assert_eq!((expiring(&party).await, on_disk(&party)), (0, 0));
    assert_eq!(party.files("waiting").await["waiting"], 0);
    pass(&party.app, 1).await;
    assert_eq!(party.app.query_i64("SELECT count(*) FROM guest_batches", []).await, 0, "nothing is left of it");
}

#[tokio::test]
async fn a_server_that_was_off_for_long_still_tells_a_week_before() {
    let party = Party::new().await;
    party.sent(0).await;

    pass(&party.app, 200).await;
    assert_eq!((expiring(&party).await, on_disk(&party)), (1, 1));
    pass(&party.app, 6).await;
    assert_eq!(on_disk(&party), 1);
    pass(&party.app, 1).await;

    assert_eq!(on_disk(&party), 0);
}

#[tokio::test]
async fn another_file_of_the_guest_starts_the_time_anew() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    party.send(&batch, "a.jpg", picture(0)).await;
    party.check().await;
    pass(&party.app, 55).await;
    assert_eq!(expiring(&party).await, 1);

    party.send(&batch, "b.jpg", picture(90)).await;
    party.check().await;

    assert_eq!(expiring(&party).await, 0, "the notice is not true any more");
    pass(&party.app, 20).await;
    assert_eq!(on_disk(&party), 2);
}

#[tokio::test]
async fn refused_files_go_after_a_week() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    party.decide("refuse", &[file]).await;

    pass(&party.app, 6).await;
    assert_eq!(on_disk(&party), 1);
    pass(&party.app, 1).await;

    assert_eq!(on_disk(&party), 0);
    assert_eq!(party.files("refused").await["refused"], 0);
}

#[tokio::test]
async fn files_that_stop_arriving_go_after_a_day_or_with_their_link() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    let announce = async || {
        let request = request(Method::POST, &format!("{batch}/files"))
            .header("Elea-Filename", "a.jpg")
            .header("Upload-Complete", "?0")
            .header("Upload-Length", "1000")
            .body("application/octet-stream", "");
        assert_eq!(party.app.send(request).await.status, StatusCode::CREATED);
    };
    announce().await;
    tidy(party.app.state()).await.expect("tidied");
    assert_eq!(on_disk(&party), 1);
    pass(&party.app, 1).await;
    assert_eq!(on_disk(&party), 0);
    assert_eq!(party.app.query_i64("SELECT count(*) FROM guest_files", []).await, 0);

    let batch = party.batch("Ben").await;
    let sent = party.send(&batch, "a.jpg", picture(0)).await;
    assert_eq!(sent.status, StatusCode::CREATED);
    let request = request(Method::POST, &format!("{batch}/files"))
        .header("Elea-Filename", "a.jpg")
        .header("Upload-Complete", "?0")
        .header("Upload-Length", "1000")
        .body("application/octet-stream", "");
    party.app.send(request).await;
    party.app.sql("DELETE FROM album_links", []).await;
    tidy(party.app.state()).await.expect("tidied");
    assert_eq!(on_disk(&party), 1, "what arrived stays for the owner");
}

#[tokio::test]
async fn rows_without_files_and_files_without_rows_are_removed() {
    let party = Party::new().await;
    let lost = party.sent(0).await;
    let (storage, derived) = (party.app.state().storage(), party.app.state().derived());
    std::fs::remove_file(storage.guest_path(lost)).expect("lost");
    let [old, new] = [Uuid::now_v7(), Uuid::now_v7()];
    let hours_ago = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
    for file in [old, new] {
        std::fs::write(storage.guest_path(file), b"bytes").expect("a file");
        std::fs::create_dir_all(derived.guest_dir(file)).expect("a directory");
    }
    std::fs::File::open(storage.guest_path(old)).expect("the file").set_modified(hours_ago).expect("aged");

    tidy(party.app.state()).await.expect("tidied");

    assert_eq!(party.files("waiting").await["waiting"], 0);
    assert!(!derived.guest_dir(lost).exists());
    assert!(!storage.guest_path(old).exists() && !derived.guest_dir(old).exists());
    assert!(storage.guest_path(new).exists() && derived.guest_dir(new).exists(), "one that just begins to arrive");
}

#[tokio::test]
async fn a_file_the_server_failed_over_again_and_again_is_given_up() {
    let party = Party::new().await;
    party.send(&party.batch("Ben").await, "a.jpg", picture(0)).await;
    party.app.sql("UPDATE guest_files SET looks = 3", []).await;

    party.check().await;

    let files = party.files("waiting").await;
    assert_eq!(files["files"][0]["state"], "unreadable");
    assert!(party.app.state().storage().guests_dir().read_dir().expect("guests").next().is_some(), "it stays");
}

#[tokio::test]
async fn files_taken_in_twice_at_once_become_one_asset() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    let user = party.anna.id.parse().expect("an id");

    let (first, second) =
        tokio::join!(take_in(party.app.state(), user, vec![file]), take_in(party.app.state(), user, vec![file]));

    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1, "{first:?} {second:?}");
    assert_eq!(party.app.query_i64("SELECT count(*) FROM assets", []).await, 1);
}

#[tokio::test]
async fn an_interrupted_taking_in_is_finished_by_doing_it_again() {
    let party = Party::new().await;
    let file = party.sent(0).await;
    let bytes = std::fs::read(party.app.state().storage().guest_path(file)).expect("the file");
    // As when the server stops after the original is in place and before the database knows.
    let staged = party.app.state().storage().stage(bytes.as_slice(), u64::MAX).await.expect("staged");
    party.app.state().storage().place(staged).await.expect("placed");

    let taken = party.decide("accept", &[file]).await;

    assert_eq!(taken.status, StatusCode::OK, "{:?}", taken.body);
    assert_ne!(taken.json()["assetIds"], json!([]));
}
