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

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

const STREAMS_PER_USER: usize = 8;
const KEEP_ALIVE: Duration = Duration::from_secs(25);
/// A stream ends after this; the client's reconnect checks its session again, so a revoked one stops listening.
const LIFETIME: Duration = Duration::from_secs(15 * 60);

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
    changes: watch::Receiver<i64>,
    /// The sequence number sent last, or the first one to send.
    seq: i64,
    sent: bool,
    deadline: Instant,
}

#[utoipa::path(
    get,
    operation_id = "events",
    path = "/api/events",
    tag = "sync",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Server-sent events: a `change` event with the latest sequence number right away and whenever it moves, comments to keep the connection open. The stream ends after 15 minutes or when the server stops; reconnect then.", content_type = "text/event-stream", body = ChangeEvent),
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
    // Subscribed before reading, so no change between the two is missed.
    let changes = state.changes();
    let seq = state.store().read(|conn| Ok::<_, Error>(db::current_seq(conn)?)).await?;
    let watcher = Watcher { slot, changes, seq, sent: false, deadline: Instant::now() + LIFETIME };
    let events = stream::unfold(watcher, |mut watcher| async move {
        while watcher.sent {
            tokio::select! {
                moved = watcher.changes.changed() => moved.ok()?,
                () = watcher.slot.state.stopped() => return None,
                () = tokio::time::sleep_until(watcher.deadline) => return None,
            }
            let seq = *watcher.changes.borrow_and_update();
            if seq > watcher.seq {
                watcher.seq = seq;
                break;
            }
        }
        watcher.sent = true;
        Some((Event::default().event("change").json_data(ChangeEvent { seq: watcher.seq }), watcher))
    });
    Ok(Sse::new(events).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::Body;
    use axum::http::{Method, Response, StatusCode, header};
    use http_body_util::BodyExt;
    use serde_json::json;

    use super::STREAMS_PER_USER;
    use crate::api::assets::tests::asset;
    use crate::api::commands::tests::command;
    use crate::testing::{Session, TestApp, request};

    async fn open(app: &TestApp, session: &Session) -> Response<Body> {
        app.open(request(Method::GET, "/api/events").session(session).empty()).await
    }

    /// The next frame of the stream as text, or `None` once it ended.
    async fn next(body: &mut Body) -> Option<String> {
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame()).await.expect("a frame in time")?;
        let data = frame.expect("a frame").into_data().expect("data");
        Some(String::from_utf8(data.to_vec()).expect("text"))
    }

    fn change(seq: i64) -> String {
        format!("event: change\ndata: {}\n\n", json!({ "seq": seq }))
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
