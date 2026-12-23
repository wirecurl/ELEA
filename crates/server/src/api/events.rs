use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use elea_protocol::{ChangeEvent, ErrorBody};
use futures_util::{Stream, stream};
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth::{Auth, Credential};
use crate::db;
use crate::db::sync::Latest;
use crate::error::Error;
use crate::state::AppState;

const STREAMS_PER_USER: usize = 8;
const KEEP_ALIVE: Duration = Duration::from_secs(25);
/// A stream ends after this, so one whose session ran out unused stops listening too.
const LIFETIME: Duration = Duration::from_secs(15 * 60);
/// Each check reads what the user sees, so a burst of changes is checked once per interval, not once per change.
const CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// How many event streams each user has open.
#[derive(Debug, Default)]
pub struct Streams(Mutex<HashMap<Uuid, usize>>);

impl Streams {
    fn open(&self, state: &AppState, user: Uuid) -> Option<Slot> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(user).or_default();
        if *count >= STREAMS_PER_USER {
            return None;
        }
        *count += 1;
        Some(Slot { state: state.clone(), user })
    }
}

/// One open stream of a user, given back when the stream is dropped.
struct Slot {
    state: AppState,
    user: Uuid,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut open = self.state.streams().0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.user) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.user);
            }
        }
    }
}

struct Watcher {
    slot: Slot,
    credential: Credential,
    changes: watch::Receiver<i64>,
    sign_outs: watch::Receiver<u64>,
    /// The user's latest sequence numbers, as sent last or about to be sent first.
    seq: Latest,
    sent: bool,
    checked: Instant,
    deadline: Instant,
}

impl Watcher {
    /// Waits until something may have changed for the user, or `None` once the stream should end.
    async fn wait(&mut self) -> Option<()> {
        let state = self.slot.state.clone();
        tokio::select! {
            moved = self.changes.changed() => moved.ok()?,
            ended = self.sign_outs.changed() => ended.ok()?,
            () = state.stopped() => return None,
            () = tokio::time::sleep_until(self.deadline) => return None,
        }
        tokio::select! {
            () = tokio::time::sleep_until(self.checked + CHECK_INTERVAL) => {}
            () = state.stopped() => return None,
            () = tokio::time::sleep_until(self.deadline) => return None,
        }
        self.changes.mark_unchanged();
        self.sign_outs.mark_unchanged();
        self.checked = Instant::now();
        Some(())
    }
}

/// The user's latest sequence numbers, or `None` once the session or device that opened the stream is gone.
async fn latest(state: &AppState, user: Uuid, credential: Credential) -> Result<Option<Latest>, Error> {
    let now = db::now();
    state
        .store()
        .read(move |conn| {
            Ok::<_, Error>(if credential.is_live(conn, now)? { Some(db::sync::latest(conn, user)?) } else { None })
        })
        .await
}

#[utoipa::path(
    get,
    operation_id = "events",
    path = "/api/events",
    tag = "sync",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Server-sent events: a `change` event with the user's latest sequence number right away and whenever something the user sees changes, comments to keep the connection open. The stream ends after 15 minutes, when its session or device is signed out, or when the server stops; reconnect then.", content_type = "text/event-stream", body = ChangeEvent),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_streams`: the user has 8 streams open", body = ErrorBody),
    )
)]
pub(super) async fn stream(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<Sse<impl Stream<Item = Result<Event, axum::Error>>>, Error> {
    let slot = state.streams().open(&state, auth.user).ok_or_else(|| {
        Error::client(StatusCode::TOO_MANY_REQUESTS, "too_many_streams", "too many event streams are open")
    })?;
    // Subscribed before reading, so no change or sign-out between the two is missed.
    let changes = state.changes();
    let sign_outs = state.sign_outs();
    let seq = latest(&state, auth.user, auth.credential).await?.ok_or_else(Error::unauthenticated)?;
    let now = Instant::now();
    let watcher = Watcher {
        slot,
        credential: auth.credential,
        changes,
        sign_outs,
        seq,
        sent: false,
        checked: now,
        deadline: now + LIFETIME,
    };
    let events = stream::unfold(watcher, |mut watcher| async move {
        while watcher.sent {
            watcher.wait().await?;
            let latest = latest(&watcher.slot.state, watcher.slot.user, watcher.credential).await;
            match latest {
                Ok(Some(seq)) if seq.anything > watcher.seq.anything => {
                    watcher.seq = seq;
                    break;
                }
                Ok(Some(_)) => {}
                Ok(None) => return None,
                Err(error) => {
                    tracing::warn!(%error, "an event stream could not read what changed and ends");
                    return None;
                }
            }
        }
        watcher.sent = true;
        let change = ChangeEvent { seq: watcher.seq.anything, library_seq: watcher.seq.library };
        Some((Event::default().event("change").json_data(change), watcher))
    });
    Ok(Sse::new(events).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::Body;
    use axum::extract::State;
    use axum::http::{Method, Response, StatusCode, header};
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;
    use serde_json::json;
    use uuid::Uuid;

    use super::{ChangeEvent, STREAMS_PER_USER};
    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::{answer, invite, leave, shared_with};
    use crate::api::people::tests as people;
    use crate::api::{notices, shared_assets};
    use crate::auth::{Auth, Credential};
    use crate::testing::{PASSWORD, Session, TestApp, request};

    #[tokio::test]
    async fn a_device_revoked_before_its_stream_subscribed_gets_no_stream() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (device, _) = app.device("anna").await;
        let user = Uuid::parse_str(&anna.id).expect("a user id");
        let auth = Auth { user, is_admin: false, credential: Credential::Device(device.parse().expect("a device id")) };
        let revoked = app.send(request(Method::DELETE, &format!("/api/devices/{device}")).session(&anna).empty()).await;
        assert_eq!(revoked.status, StatusCode::NO_CONTENT);

        let opened = super::stream(State(app.state().clone()), auth).await;

        assert_eq!(opened.err().map(|error| error.into_response().status()), Some(StatusCode::UNAUTHORIZED));
    }

    async fn open(app: &TestApp, session: &Session) -> Response<Body> {
        app.open(request(Method::GET, "/api/events").session(session).empty()).await
    }

    /// The next frame of the stream as text, or `None` once it ended.
    async fn next(body: &mut Body) -> Option<String> {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame()).await.expect("a frame in time")?;
        let data = frame.expect("a frame").into_data().expect("data");
        Some(String::from_utf8(data.to_vec()).expect("text"))
    }

    /// The frame after a change that is not only about people.
    fn change(seq: i64) -> String {
        let change = ChangeEvent { seq, library_seq: seq };
        format!("event: change\ndata: {}\n\n", serde_json::to_string(&change).expect("json"))
    }

    #[tokio::test]
    async fn a_client_hears_the_latest_change_on_connecting_and_each_one_after() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photo = asset(&app, &anna).await;
        let response = open(&app, &anna).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "text/event-stream");
        let mut body = response.into_body();
        let seq = app.query_i64("SELECT value FROM sequence", []).await;

        assert_eq!(next(&mut body).await, Some(change(seq)));

        let favourite = json!({ "type": "setFavourite", "assetIds": [photo], "favourite": true });
        assert_eq!(command(&app, &anna, &favourite).await.status, StatusCode::OK);

        assert_eq!(next(&mut body).await, Some(change(seq + 1)));
    }

    fn change_in(frame: &str) -> ChangeEvent {
        let data = frame.strip_prefix("event: change\ndata: ").expect("a change event").trim_end();
        serde_json::from_str(data).expect("a change")
    }

    fn seq_of(frame: &str) -> i64 {
        change_in(frame).seq
    }

    #[tokio::test]
    async fn a_change_of_people_alone_leaves_the_library_as_it_was() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let shown = people::photos(&app, &anna, dir.path(), &["red"], 3).await;
        let person = people::first(&app, shown[0]).await.expect("a person");
        let mut body = open(&app, &anna).await.into_body();
        let before = change_in(&next(&mut body).await.expect("a first event"));

        let rename = json!({ "type": "renamePerson", "personId": person, "name": "Anna" });
        assert_eq!(command(&app, &anna, &rename).await.status, StatusCode::OK);

        let after = change_in(&next(&mut body).await.expect("an event"));
        assert!(after.seq > before.seq);
        assert_eq!(after.library_seq, before.library_seq);
    }

    fn favourite(asset: Uuid) -> serde_json::Value {
        json!({ "type": "setFavourite", "assetIds": [asset], "favourite": true })
    }

    #[tokio::test]
    async fn a_client_hears_nothing_of_what_other_users_do_in_their_own_libraries() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let annas = asset(&app, &anna).await;
        let bens = asset(&app, &ben).await;
        assert_eq!(command(&app, &ben, &favourite(bens)).await.status, StatusCode::OK);
        let mut body = open(&app, &anna).await.into_body();

        let first = seq_of(&next(&mut body).await.expect("a first event"));
        let current = app.query_i64("SELECT value FROM sequence", []).await;
        assert!(first < current, "ben's favourite is not anna's latest change");

        let unfavourite = json!({ "type": "setFavourite", "assetIds": [bens], "favourite": false });
        assert_eq!(command(&app, &ben, &unfavourite).await.status, StatusCode::OK);
        assert_eq!(command(&app, &anna, &favourite(annas)).await.status, StatusCode::OK);
        let current = app.query_i64("SELECT value FROM sequence", []).await;

        assert_eq!(next(&mut body).await, Some(change(current)), "only anna's own change is announced");
    }

    #[tokio::test]
    async fn members_hear_of_each_others_changes_in_the_shared_library() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let photo = asset(&app, &ben).await;
        assert_eq!(move_to(&app, &ben, &[photo], "shared").await.status, StatusCode::NO_CONTENT);
        let mut body = open(&app, &anna).await.into_body();
        assert!(next(&mut body).await.is_some());

        assert_eq!(command(&app, &ben, &favourite(photo)).await.status, StatusCode::OK);
        let current = app.query_i64("SELECT value FROM sequence", []).await;

        assert_eq!(next(&mut body).await, Some(change(current)));
    }

    /// A stream of the user, past the event it starts with.
    async fn listen(app: &TestApp, session: &Session) -> Body {
        let mut body = open(app, session).await.into_body();
        assert!(next(&mut body).await.is_some());
        body
    }

    async fn quiet(body: &mut Body) -> bool {
        tokio::time::timeout(Duration::from_secs(1), body.frame()).await.is_err()
    }

    #[tokio::test]
    async fn the_invitee_and_the_members_hear_of_an_invitation_and_its_answer_and_nobody_else() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        let dora = app.sign_up("dora", false).await;
        shared_with(&app, &anna, &[&cleo]).await;
        let (mut annas, mut bens, mut cleos) =
            (listen(&app, &anna).await, listen(&app, &ben).await, listen(&app, &cleo).await);
        let mut doras = listen(&app, &dora).await;
        let doras_latest = app.latest(&dora).await;

        let invitation = invite(&app, &anna, &ben.id).await.json()["id"].as_str().expect("id").to_owned();
        let invited = app.query_i64("SELECT value FROM sequence", []).await;
        for body in [&mut annas, &mut bens, &mut cleos] {
            assert_eq!(next(body).await, Some(change(invited)));
        }

        assert_eq!(answer(&app, &ben, &invitation, "decline").await.status, StatusCode::NO_CONTENT);
        let declined = app.query_i64("SELECT value FROM sequence", []).await;
        for body in [&mut annas, &mut bens, &mut cleos] {
            assert_eq!(next(body).await, Some(change(declined)));
        }

        assert!(quiet(&mut doras).await, "dora is neither invited nor a member");
        assert_eq!(app.latest(&dora).await, doras_latest);
    }

    #[tokio::test]
    async fn a_users_other_devices_hear_of_new_contribution_rules_and_nobody_else() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (_, token) = app.device("anna").await;
        let mut annas_phone = app.open(request(Method::GET, "/api/events").bearer(&token).empty()).await.into_body();
        assert!(next(&mut annas_phone).await.is_some());
        let mut bens = listen(&app, &ben).await;
        let bens_latest = app.latest(&ben).await;
        let rules = json!({ "rules": [{ "startDate": "2024-01-01", "cameraOnly": true }] });
        let put =
            |body: &serde_json::Value| request(Method::PUT, "/api/me/contribution-rules").session(&anna).json(body);

        assert_eq!(app.send(put(&rules)).await.status, StatusCode::OK);
        let changed = app.query_i64("SELECT value FROM sequence", []).await;
        assert_eq!(next(&mut annas_phone).await, Some(change(changed)));
        assert_eq!(app.latest(&anna).await, changed);

        assert_eq!(app.send(put(&rules)).await.status, StatusCode::OK);
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, changed, "the same rules change nothing");
        assert!(quiet(&mut annas_phone).await);

        assert_eq!(app.send(put(&json!({ "rules": [] }))).await.status, StatusCode::OK);
        let emptied = app.query_i64("SELECT value FROM sequence", []).await;
        assert_eq!(next(&mut annas_phone).await, Some(change(emptied)));

        assert!(quiet(&mut bens).await, "ben shares the library, not anna's rules");
        assert_eq!(app.latest(&ben).await, bens_latest);
    }

    #[tokio::test]
    async fn a_contributor_hears_of_their_notices_and_nobody_else_of_marking_them_seen() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        let dora = app.sign_up("dora", false).await;
        shared_with(&app, &anna, &[&ben, &cleo]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        let (mut annas_stream, mut bens, mut cleos) =
            (listen(&app, &anna).await, listen(&app, &ben).await, listen(&app, &cleo).await);
        let mut doras = listen(&app, &dora).await;
        let doras_latest = app.latest(&dora).await;

        assert_eq!(command(&app, &ben, &json!({ "type": "trash", "assetIds": annas })).await.status, StatusCode::OK);
        let trashed = app.query_i64("SELECT value FROM sequence", []).await;
        for body in [&mut annas_stream, &mut bens, &mut cleos] {
            assert_eq!(next(body).await, Some(change(trashed)), "the asset changed for every member");
        }
        assert_eq!(app.query_i64("SELECT notices_seq FROM users WHERE id = ?1", [anna.id.clone()]).await, trashed);

        let notice = notices(&app, &anna).await["notices"][0]["id"].as_str().expect("id").to_owned();
        let body = json!({ "noticeIds": [notice] });
        let seen = app.send(request(Method::POST, "/api/me/notices/seen").session(&anna).json(&body)).await;
        assert_eq!(seen.status, StatusCode::NO_CONTENT);
        let marked = app.query_i64("SELECT value FROM sequence", []).await;
        assert_eq!(next(&mut annas_stream).await, Some(change(marked)));
        assert_eq!(app.latest(&anna).await, marked);

        assert!(quiet(&mut cleos).await, "a third member hears nothing of anna's notices");
        assert!(quiet(&mut bens).await);
        assert_eq!((app.latest(&ben).await, app.latest(&cleo).await), (trashed, trashed));
        assert!(quiet(&mut doras).await, "dora is not a member");
        assert_eq!(app.latest(&dora).await, doras_latest);
    }

    #[tokio::test]
    async fn a_disabled_invitee_stops_listening_and_disabled_users_are_not_invited() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[]).await;
        assert_eq!(invite(&app, &anna, &ben.id).await.status, StatusCode::CREATED);
        let mut bens = listen(&app, &ben).await;

        let url = format!("/api/admin/users/{}", ben.id);
        let disabled = app.send(request(Method::PATCH, &url).session(&admin).json(&json!({ "disabled": true }))).await;
        assert_eq!(disabled.status, StatusCode::OK);
        assert_eq!(next(&mut bens).await, None, "the stream ends without an event");

        let cleo = app.sign_up("cleo", false).await;
        let url = format!("/api/admin/users/{}", cleo.id);
        app.send(request(Method::PATCH, &url).session(&admin).json(&json!({ "disabled": true }))).await;
        let seq = app.query_i64("SELECT value FROM sequence", []).await;
        let latest = (app.latest(&anna).await, app.latest(&cleo).await);
        let refused = invite(&app, &anna, &cleo.id).await;

        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "user_not_found".to_owned()));
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, seq, "a refused invitation changes nothing");
        assert_eq!((app.latest(&anna).await, app.latest(&cleo).await), latest);
        let reopened = app.send(request(Method::GET, "/api/events").session(&ben).empty()).await;
        assert_eq!(reopened.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn an_invitee_hears_that_the_library_dissolved_and_can_no_longer_decline() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[]).await;
        let invitation = invite(&app, &anna, &ben.id).await.json()["id"].as_str().expect("id").to_owned();
        let mut bens = listen(&app, &ben).await;
        let before = app.latest(&ben).await;

        assert_eq!(leave(&app, &anna, "everything").await.status, StatusCode::NO_CONTENT);
        let dissolved = seq_of(&next(&mut bens).await.expect("an event"));
        assert!(dissolved > before);
        assert_eq!(dissolved, app.latest(&ben).await);

        let declined = answer(&app, &ben, &invitation, "decline").await;
        assert_eq!(
            (declined.status, declined.error()),
            (StatusCode::NOT_FOUND, "library_invitation_not_found".to_owned())
        );
        assert!(quiet(&mut bens).await, "a refused answer changes nothing");
        assert_eq!(app.latest(&ben).await, dissolved);
    }

    #[tokio::test]
    async fn a_revoked_device_stops_listening_at_once() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (device, token) = app.device("anna").await;
        let mut body = app.open(request(Method::GET, "/api/events").bearer(&token).empty()).await.into_body();
        let mut web = open(&app, &anna).await.into_body();
        assert!(next(&mut body).await.is_some());
        assert!(next(&mut web).await.is_some());

        let revoked = app.send(request(Method::DELETE, &format!("/api/devices/{device}")).session(&anna).empty()).await;
        assert_eq!(revoked.status, StatusCode::NO_CONTENT);

        assert_eq!(next(&mut body).await, None);
        assert!(tokio::time::timeout(Duration::from_secs(1), web.frame()).await.is_err(), "the web session listens on");
    }

    #[tokio::test]
    async fn a_disabled_user_stops_listening_on_every_stream() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let mut device = app.open(request(Method::GET, "/api/events").bearer(&token).empty()).await.into_body();
        let mut web = open(&app, &anna).await.into_body();
        assert!(next(&mut device).await.is_some());
        assert!(next(&mut web).await.is_some());

        let url = format!("/api/admin/users/{}", anna.id);
        let disabled = app.send(request(Method::PATCH, &url).session(&admin).json(&json!({ "disabled": true }))).await;
        assert_eq!(disabled.status, StatusCode::OK);

        assert_eq!(next(&mut device).await, None);
        assert_eq!(next(&mut web).await, None);
    }

    #[tokio::test]
    async fn signing_out_or_a_new_password_ends_the_streams_of_the_sessions_it_ends() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let other = Session {
            id: anna.id.clone(),
            cookie: app.sign_in("anna", PASSWORD).await.session_cookie().expect("a cookie"),
        };
        let third = Session {
            id: anna.id.clone(),
            cookie: app.sign_in("anna", PASSWORD).await.session_cookie().expect("a cookie"),
        };
        let mut streams = Vec::new();
        for session in [&anna, &other, &third] {
            let mut body = open(&app, session).await.into_body();
            assert!(next(&mut body).await.is_some());
            streams.push(body);
        }

        let signed_out = app.send(request(Method::DELETE, "/api/auth/session").session(&third).empty()).await;
        assert_eq!(signed_out.status, StatusCode::NO_CONTENT);
        assert_eq!(next(&mut streams[2]).await, None);

        let body = json!({ "currentPassword": PASSWORD, "newPassword": "a new password" });
        let changed = app.send(request(Method::POST, "/api/me/password").session(&anna).json(&body)).await;
        assert_eq!(changed.status, StatusCode::NO_CONTENT);
        assert_eq!(next(&mut streams[1]).await, None);
        assert!(
            tokio::time::timeout(Duration::from_secs(1), streams[0].frame()).await.is_err(),
            "the session that changed the password listens on"
        );
    }

    #[tokio::test]
    async fn an_app_listens_with_its_device_token_and_strangers_not_at_all() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        let device = app.open(request(Method::GET, "/api/events").bearer(&token).empty()).await;
        let stranger = app.send(request(Method::GET, "/api/events").empty()).await;

        assert_eq!(device.status(), StatusCode::OK);
        assert_eq!((stranger.status, stranger.error()), (StatusCode::UNAUTHORIZED, "unauthenticated".to_owned()));
    }

    #[tokio::test]
    async fn a_user_has_a_limited_number_of_streams_and_gets_one_back_when_another_closes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let mut streams = Vec::new();
        for _ in 0..STREAMS_PER_USER {
            let response = open(&app, &anna).await;
            assert_eq!(response.status(), StatusCode::OK);
            streams.push(response);
        }

        let refused = app.send(request(Method::GET, "/api/events").session(&anna).empty()).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::TOO_MANY_REQUESTS, "too_many_streams".to_owned()));
        assert_eq!(open(&app, &ben).await.status(), StatusCode::OK, "the limit is per user");

        streams.pop();
        assert_eq!(open(&app, &anna).await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn streams_end_when_the_server_stops() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut body = open(&app, &anna).await.into_body();
        assert!(next(&mut body).await.is_some());

        app.state().stop();

        assert_eq!(next(&mut body).await, None);
    }
}
