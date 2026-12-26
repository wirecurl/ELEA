use axum::extract::State;
use elea_protocol::{ErrorBody, Pin};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "list_pins",
    path = "/api/pins",
    tag = "collections",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "What the user pinned to the top of their collections, in their order. What they no longer see is left out and comes back with it. The commands `pin`, `unpin` and `movePin` change it", body = [Pin]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Pin>>, Error> {
    Ok(axum::Json(state.store().read(move |conn| db::pins::list(conn, auth.user)).await?))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::album_members::tests::share;
    use crate::api::album_rules::tests::person as somebody;
    use crate::api::albums::tests::create;
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::{answer, invite, leave, shared_with};
    use crate::api::timeline::tests::{MAY, add, get};
    use crate::testing::{Session, TestApp, request};

    const BASEL: u32 = 2_661_604;

    async fn pins(app: &TestApp, session: &Session) -> Vec<Value> {
        get(app, session, "/api/pins").await.as_array().expect("a list").clone()
    }

    async fn run(app: &TestApp, session: &Session, command_body: &Value) {
        let response = command(app, session, command_body).await;
        assert_eq!(response.status, StatusCode::OK, "{command_body}: {:?}", response.body);
    }

    async fn pin(app: &TestApp, session: &Session, pin: &Value) {
        run(app, session, &json!({ "type": "pin", "pin": pin })).await;
    }

    async fn refusal(app: &TestApp, session: &Session, pin: &Value) -> (StatusCode, String) {
        let response = command(app, session, &json!({ "type": "pin", "pin": pin })).await;
        (response.status, response.error())
    }

    fn of(collection: &str) -> Value {
        json!({ "kind": "collection", "collection": collection })
    }

    fn album(id: Uuid) -> Value {
        json!({ "kind": "album", "albumId": id })
    }

    fn person(id: Uuid) -> Value {
        json!({ "kind": "person", "personId": id })
    }

    #[tokio::test]
    async fn a_user_pins_moves_and_unpins_for_themselves_alone() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        assert_eq!(pins(&app, &anna).await, [Value::Null; 0], "nothing until they do");
        let (favourites, places) = (json!({ "kind": "favourites" }), json!({ "kind": "places" }));
        let (videos, raw) = (of("videos"), of("raw"));

        for each in [&favourites, &places, &videos, &raw, &places] {
            pin(&app, &anna, each).await;
        }
        assert_eq!(pins(&app, &anna).await, [favourites.clone(), places.clone(), videos.clone(), raw.clone()]);
        assert_eq!(pins(&app, &ben).await, [Value::Null; 0]);

        for (moved, before, expected) in [
            (&raw, Some(&places), [&favourites, &raw, &places, &videos]),
            (&favourites, Some(&videos), [&raw, &places, &favourites, &videos]),
            (&raw, None, [&places, &favourites, &videos, &raw]),
            (&videos, Some(&videos), [&places, &favourites, &videos, &raw]),
            (&places, Some(&of("receipts")), [&favourites, &videos, &raw, &places]),
        ] {
            run(&app, &anna, &json!({ "type": "movePin", "pin": moved, "before": before })).await;
            assert_eq!(pins(&app, &anna).await.iter().collect::<Vec<_>>(), expected, "{moved} before {before:?}");
        }

        run(&app, &anna, &json!({ "type": "unpin", "pin": videos })).await;
        run(&app, &anna, &json!({ "type": "unpin", "pin": videos })).await;
        run(&app, &anna, &json!({ "type": "movePin", "pin": videos })).await;
        assert_eq!(pins(&app, &anna).await, [favourites, raw, places], "what was taken away stays away");
    }

    #[tokio::test]
    async fn the_user_alone_hears_of_a_change_and_nobody_of_none() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let (annas, bens) = (app.latest(&anna).await, app.latest(&ben).await);

        pin(&app, &anna, &of("videos")).await;
        let pinned = app.latest(&anna).await;
        assert!(pinned > annas);
        pin(&app, &anna, &of("videos")).await;
        run(&app, &anna, &json!({ "type": "movePin", "pin": of("videos") })).await;
        run(&app, &anna, &json!({ "type": "unpin", "pin": of("raw") })).await;

        assert_eq!((app.latest(&anna).await, app.latest(&ben).await), (pinned, bens));
    }

    #[tokio::test]
    async fn an_album_shows_among_the_pins_while_it_is_shared_and_goes_with_it() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        let holiday = create(&app, &anna, "Holiday").await;
        assert_eq!(
            refusal(&app, &ben, &album(holiday)).await,
            (StatusCode::NOT_FOUND, "album_not_found".to_owned()),
            "not his yet"
        );
        share(&app, &anna, holiday, &ben, "viewer").await;
        for each in [&of("raw"), &album(holiday), &of("videos")] {
            pin(&app, &ben, each).await;
        }
        pin(&app, &anna, &album(holiday)).await;
        let all = [of("raw"), album(holiday), of("videos")];

        let members = format!("/api/albums/{holiday}/members/{}", ben.id);
        let ended = app.send(request(Method::DELETE, &members).session(&anna).empty()).await;
        assert_eq!(ended.status, StatusCode::NO_CONTENT);
        assert_eq!(pins(&app, &ben).await, [of("raw"), of("videos")], "out of his sight");
        run(&app, &ben, &json!({ "type": "movePin", "pin": of("raw"), "before": of("videos") })).await;
        share(&app, &anna, holiday, &ben, "viewer").await;
        assert_eq!(pins(&app, &ben).await.len(), 3, "back with it");
        run(&app, &ben, &json!({ "type": "movePin", "pin": of("raw"), "before": album(holiday) })).await;
        assert_eq!(pins(&app, &ben).await, all);

        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": holiday })).await;
        assert_eq!(pins(&app, &ben).await, [of("raw"), of("videos")]);
        assert_eq!(app.query_i64("SELECT count(*) FROM pins", []).await, 2, "gone for good, for everybody");
    }

    #[tokio::test]
    async fn a_pin_goes_on_with_who_takes_over_from_a_person_and_out_of_the_shared_library() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let photo = add(&app, &anna, "shared", 1, Some(MAY)).await;
        let (mia, twin) = (somebody(&app, None, &[photo]).await, somebody(&app, None, &[photo]).await);
        pin(&app, &anna, &person(twin)).await;
        pin(&app, &anna, &person(mia)).await;
        pin(&app, &ben, &person(mia)).await;
        let cleo = app.sign_up("cleo", false).await;
        assert_eq!(refusal(&app, &cleo, &person(mia)).await, (StatusCode::NOT_FOUND, "person_not_found".to_owned()));

        run(&app, &anna, &json!({ "type": "mergePeople", "personId": mia, "otherIds": [twin] })).await;
        assert_eq!(pins(&app, &anna).await, [person(mia)], "one pin of one person");
        pin(&app, &anna, &person(twin)).await;
        assert_eq!(pins(&app, &anna).await, [person(mia)], "also for a client that does not know it yet");

        assert_eq!(leave(&app, &anna, "mine").await.status, StatusCode::NO_CONTENT);
        let copy = pins(&app, &anna).await;
        assert_eq!(copy.len(), 1);
        assert_ne!(copy[0], person(mia), "her own copy");
        assert_eq!(pins(&app, &ben).await, [person(mia)]);

        run(&app, &ben, &json!({ "type": "unpin", "pin": person(twin) })).await;
        assert_eq!(pins(&app, &ben).await, [Value::Null; 0]);
    }

    #[tokio::test]
    async fn a_person_of_a_library_left_is_told_again_when_the_user_is_back() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let photo = add(&app, &anna, "shared", 1, Some(MAY)).await;
        let mia = somebody(&app, None, &[photo]).await;
        pin(&app, &ben, &person(mia)).await;

        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);
        assert_eq!(pins(&app, &ben).await, [Value::Null; 0]);

        let invitation = invite(&app, &anna, &ben.id).await.json()["id"].as_str().expect("an id").to_owned();
        assert_eq!(answer(&app, &ben, &invitation, "accept").await.status, StatusCode::OK);
        assert_eq!(pins(&app, &ben).await, [person(mia)]);
    }

    #[tokio::test]
    async fn a_place_shows_while_the_user_has_a_photo_from_there() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        let photo = add(&app, &anna, "personal", 1, Some(MAY)).await;
        app.sql(
            "INSERT INTO places (id, city, region, country, latitude, longitude) VALUES (?1, 'Basel', NULL, 'CH', 1.5, 2.5)",
            [BASEL],
        )
        .await;
        app.sql("UPDATE assets SET place_id = ?1, place_checked = 1", [BASEL]).await;
        let basel = json!({ "kind": "place", "placeId": BASEL });
        let none = (StatusCode::NOT_FOUND, "place_not_found".to_owned());

        assert_eq!(refusal(&app, &ben, &basel).await, none, "a photo of somebody else is not told");
        assert_eq!(refusal(&app, &anna, &json!({ "kind": "place", "placeId": 1 })).await, none);
        pin(&app, &anna, &basel).await;
        assert_eq!(pins(&app, &anna).await, std::slice::from_ref(&basel));

        run(&app, &anna, &json!({ "type": "trash", "assetIds": [photo] })).await;
        assert_eq!(pins(&app, &anna).await, [Value::Null; 0]);
        run(&app, &anna, &json!({ "type": "restore", "assetIds": [photo] })).await;
        assert_eq!(pins(&app, &anna).await, [basel]);
    }

    #[tokio::test]
    async fn refuses_what_nobody_can_pin_and_more_than_a_hundred() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for body in [
            json!({ "kind": "trash" }),
            json!({ "kind": "collection" }),
            of("holidays"),
            json!({ "kind": "album", "albumId": "x" }),
            json!("favourites"),
            json!(null),
        ] {
            assert_eq!(
                refusal(&app, &anna, &body).await,
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{body}"
            );
        }
        let mut last = Uuid::nil();
        for number in 0..100 {
            last = create(&app, &anna, &format!("Album {number}")).await;
            pin(&app, &anna, &album(last)).await;
        }

        let full = (StatusCode::CONFLICT, "too_many_pins".to_owned());
        assert_eq!(refusal(&app, &anna, &of("videos")).await, full);
        pin(&app, &anna, &album(last)).await;
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": last })).await;
        pin(&app, &anna, &of("videos")).await;
        assert_eq!(pins(&app, &anna).await.len(), 100);
        let stranger = app.send(request(Method::GET, "/api/pins").empty()).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
    }
}
