use axum::extract::{Request, State};
use axum::response::Response;
use elea_protocol::{ErrorBody, Paging, PeopleList, PeopleSuggestions, PersonFaces, PersonSummary, TimelineScope};
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::Window;
use super::assets::{render, serve_derived};
use crate::auth::Auth;
use crate::db;
use crate::db::sight::Libraries;
use crate::derived::Rendition;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::faces::CutError;
use crate::jobs::{Derive, Job, Priority};
use crate::state::AppState;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(suggestions))
        .routes(routes!(show))
        .routes(routes!(faces))
        .routes(routes!(face_thumbnail))
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
struct PeopleQuery {
    scope: TimelineScope,
}

#[utoipa::path(
    get,
    operation_id = "list_people",
    path = "/api/people",
    tag = "people",
    security(("session" = []), ("device" = [])),
    params(PeopleQuery),
    responses(
        (status = OK, description = "The people of the libraries in the scope, hidden ones too: those with a name \
          first, then by their number of photos", body = PeopleList),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<PeopleQuery>,
) -> Result<axum::Json<PeopleList>, Error> {
    let people = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            Ok::<_, Error>(PeopleList {
                enabled: db::settings::faces_enabled(conn)?,
                people: db::people::list(conn, libraries)?,
                suggestion_count: db::people::suggestion_count(conn, libraries)?,
            })
        })
        .await?;
    Ok(axum::Json(people))
}

#[utoipa::path(
    get,
    operation_id = "people_suggestions",
    path = "/api/people/suggestions",
    tag = "people",
    security(("session" = []), ("device" = [])),
    params(PeopleQuery),
    responses(
        (status = OK, description = "Faces that may be a person's and people who may be one, for a user to say", body = PeopleSuggestions),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
async fn suggestions(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<PeopleQuery>,
) -> Result<axum::Json<PeopleSuggestions>, Error> {
    let suggestions = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            db::people::suggestions(conn, auth.user, libraries)
        })
        .await?;
    Ok(axum::Json(suggestions))
}

#[utoipa::path(
    get,
    operation_id = "show_person",
    path = "/api/people/{id}",
    tag = "people",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The person")),
    responses(
        (status = OK, description = "The person", body = PersonSummary),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`person_not_found`", body = ErrorBody),
    )
)]
async fn show(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<PersonSummary>, Error> {
    let person = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, TimelineScope::All)?;
            db::people::get(conn, auth.user, libraries, id)
        })
        .await?;
    Ok(axum::Json(person))
}

#[utoipa::path(
    get,
    operation_id = "person_faces",
    path = "/api/people/{id}/faces",
    tag = "people",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The person"), Paging),
    responses(
        (status = OK, description = "The person's faces outside the trash, the best looking first", body = PersonFaces),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`person_not_found`", body = ErrorBody),
    )
)]
async fn faces(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<PersonFaces>, Error> {
    let window = Window::of(paging)?;
    let faces = state
        .store()
        .read(move |conn| {
            db::people::library_of(conn, auth.user, id)?;
            let libraries = Libraries::of(conn, auth.user, TimelineScope::All)?;
            Ok::<_, Error>(db::people::faces(conn, libraries, id, window.offset, window.limit)?)
        })
        .await?;
    Ok(axum::Json(faces))
}

#[utoipa::path(
    get,
    operation_id = "face_thumbnail",
    path = "/api/faces/{id}/thumbnail",
    tag = "people",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The face")),
    responses(
        (status = OK, description = "The face as a JPEG of 256 x 256 pixels; revalidate with `If-None-Match`", content_type = "image/jpeg"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`face_not_found`; `not_ready` while the photo is being rendered, show a placeholder and ask again later; `rendition_unavailable` when it cannot be", body = ErrorBody),
    )
)]
async fn face_thumbnail(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let user = auth.user;
    let place = || {
        let found = state.store().read(move |conn| Ok::<_, Error>(db::faces::place(conn, user, id)?));
        async { found.await?.ok_or_else(|| Error::not_found("face_not_found")) }
    };
    let (asset, area, turn) = place().await?;
    let path = state.derived().face_path(asset, id, area, turn);
    if !tokio::fs::try_exists(&path).await.map_err(Error::internal)? {
        let preview = state.derived().path(asset, Rendition::Preview);
        match state.faces().cut_out(preview, area, turn, path.clone()).await {
            Ok(()) => state.derived().remove_other_cut_outs(asset, id, &path).await.map_err(Error::internal)?,
            Err(CutError::Missing) => {
                return Err(render(&state, Job::Derive(Derive { asset }), Priority::Upload).await?);
            }
            Err(error) => {
                tracing::warn!(%asset, face = %id, %error, "cannot cut out a face");
                return Err(Error::not_found("rendition_unavailable"));
            }
        }
        // A face deleted meanwhile leaves no picture behind.
        if let Err(error) = place().await {
            tokio::fs::remove_file(&path).await.or_else(|error| match error.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(Error::internal(error)),
            })?;
            return Err(error);
        }
    }
    serve_derived(&path, request).await.ok_or_else(|| Error::not_found("face_not_found"))
}

#[cfg(test)]
mod frame_tests;

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use axum::http::{Method, StatusCode, header};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::commands::tests::{command_with, shown};
    use crate::api::timeline::tests::{MAY, add, ids_in, stack};
    use crate::api::{command, move_to, shared_with};
    use crate::error::Error;
    use crate::jobs::faces::tests::{people_of, photo, recognised};
    use crate::jobs::search::tests::indexed;
    use crate::jobs::{Job, run_now};
    use crate::testing::{Session, TestApp, TestResponse, request};

    const NONE: [Uuid; 0] = [];

    pub(crate) async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
        app.send(request(Method::GET, uri).session(session).empty()).await
    }

    /// The people of `scope` as id, name, hidden and number of photos.
    pub(super) async fn list(app: &TestApp, session: &Session, scope: &str) -> Vec<(Uuid, Option<String>, bool, u64)> {
        let response = get(app, session, &format!("/api/people?scope={scope}")).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        let person = |person: &Value| {
            (
                id_of(person),
                person["name"].as_str().map(str::to_owned),
                person["hidden"].as_bool().expect("hidden"),
                person["photoCount"].as_u64().expect("count"),
            )
        };
        response.json()["people"].as_array().expect("people").iter().map(person).collect()
    }

    pub(super) fn id_of(value: &Value) -> Uuid {
        value["id"].as_str().expect("an id").parse().expect("a uuid")
    }

    pub(super) async fn run(app: &TestApp, session: &Session, body: &Value) -> Uuid {
        let id = Uuid::now_v7();
        let response = command_with(app, session, id, body).await;
        assert_eq!(response.status, StatusCode::OK, "{body}: {:?}", response.body);
        id
    }

    pub(super) async fn refusal(app: &TestApp, session: &Session, body: &Value) -> (StatusCode, String) {
        let response = command(app, session, body).await;
        assert_ne!(response.status, StatusCode::OK, "{body}");
        (response.status, response.error())
    }

    /// `count` photos that show `colours`, grouped.
    pub(crate) async fn photos(
        app: &TestApp,
        session: &Session,
        dir: &Path,
        colours: &[&str],
        count: usize,
    ) -> Vec<Uuid> {
        let mut assets = Vec::new();
        for _ in 0..count {
            assets.push(photo(app, session, dir, colours).await);
        }
        recognised(app).await;
        assets
    }

    /// The person the first face of the asset shows.
    pub(crate) async fn first(app: &TestApp, asset: Uuid) -> Option<Uuid> {
        people_of(app, asset).await.into_iter().next().flatten().map(|id| id.parse().expect("a uuid"))
    }

    pub(super) async fn faces_in(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Uuid> {
        shown(app, session, asset).await["faces"].as_array().expect("faces").iter().map(id_of).collect()
    }

    /// Everything users can say about people, to compare before and after.
    pub(super) async fn decisions(app: &TestApp) -> Vec<String> {
        let queries = [
            "SELECT json_array('face', id, person_id, by_hand, suggested_person_id) FROM faces ORDER BY id",
            "SELECT json_array('person', id, name, hidden, chosen_cover_face_id, cover_face_id) FROM people ORDER BY id",
            "SELECT json_array('not', face_id, person_id) FROM face_rejections ORDER BY face_id, person_id",
            "SELECT json_array('apart', person_id, other_id) FROM people_apart ORDER BY person_id, other_id",
        ];
        app.store()
            .read(move |conn| {
                let mut found = Vec::new();
                for query in queries {
                    for row in conn.prepare(query)?.query_map([], |row| row.get(0))? {
                        found.push(row?);
                    }
                }
                Ok::<_, Error>(found)
            })
            .await
            .expect("decisions")
    }

    #[tokio::test]
    async fn the_list_says_whether_the_server_looks_for_faces() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let off = get(&app, &anna, "/api/people?scope=all").await;
        assert_eq!(off.json(), json!({ "enabled": false, "people": [], "suggestionCount": 0 }));

        app.turn_faces_on().await;

        assert_eq!(get(&app, &anna, "/api/people?scope=all").await.json()["enabled"], json!(true));
    }

    #[tokio::test]
    async fn people_are_listed_for_the_members_of_their_library_alone() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let (anna, ben, carl) =
            (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("carl", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 4).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        let shared = photos(&app, &anna, dir.path(), &["blue"], 3).await;
        assert_eq!(move_to(&app, &anna, &shared, "shared").await.status, StatusCode::NO_CONTENT);
        recognised(&app).await;
        let (red, lime, blue) =
            (first(&app, red[0]).await, first(&app, lime[0]).await, first(&app, shared[0]).await.expect("blue"));
        let (red, lime) = (red.expect("red"), lime.expect("lime"));
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": lime, "name": " Zoé " })).await;
        run(&app, &anna, &json!({ "type": "setPersonHidden", "personId": red, "hidden": true })).await;

        let zoe = Some("Zoé".to_owned());
        assert_eq!(list(&app, &anna, "personal").await, [(lime, zoe, false, 3), (red, None, true, 4)]);
        assert_eq!(list(&app, &anna, "all").await.len(), 3);
        assert_eq!(list(&app, &ben, "all").await, [(blue, None, false, 3)]);
        assert_eq!(list(&app, &ben, "personal").await, []);
        assert_eq!(list(&app, &carl, "all").await, []);

        let person = get(&app, &ben, &format!("/api/people/{blue}")).await.json();
        let cover = person["coverFaceId"].as_str().expect("a cover").to_owned();
        let faces = get(&app, &ben, &format!("/api/people/{blue}/faces?limit=2")).await.json();
        assert_eq!((faces["faces"].as_array().map(Vec::len), &faces["hasMore"]), (Some(2), &json!(true)));
        let rest = get(&app, &ben, &format!("/api/people/{blue}/faces?limit=2&offset=2")).await.json();
        assert_eq!((rest["faces"].as_array().map(Vec::len), &rest["hasMore"]), (Some(1), &json!(false)));
        for (path, code) in [
            (format!("/api/people/{blue}"), "person_not_found"),
            (format!("/api/people/{blue}/faces"), "person_not_found"),
            (format!("/api/people/{red}"), "person_not_found"),
            (format!("/api/faces/{cover}/thumbnail"), "face_not_found"),
        ] {
            let response = get(&app, &carl, &path).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, code.to_owned()), "{path}");
            assert_eq!(app.send(request(Method::GET, &path).empty()).await.status, StatusCode::UNAUTHORIZED);
        }
    }

    #[tokio::test]
    async fn nobody_changes_people_of_a_library_they_are_not_in() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let (anna, carl) = (app.sign_up("anna", false).await, app.sign_up("carl", false).await);
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        let own = photos(&app, &carl, dir.path(), &["blue"], 3).await;
        let person = first(&app, red[0]).await.expect("a person");
        let other = first(&app, lime[0]).await.expect("another");
        let mine = first(&app, own[0]).await.expect("carl's own");
        let face = faces_in(&app, &anna, red[0]).await[0];
        let own_face = faces_in(&app, &carl, own[0]).await[0];
        let edit = run(&app, &anna, &json!({ "type": "keepPeopleApart", "personId": person, "otherId": other })).await;
        let before = decisions(&app).await;
        let ids = |face: Uuid| json!({ "by": "ids", "faceIds": [face] });

        for (body, code) in [
            (json!({ "type": "renamePerson", "personId": person, "name": "X" }), "person_not_found"),
            (json!({ "type": "setPersonHidden", "personId": person, "hidden": true }), "person_not_found"),
            (json!({ "type": "setPersonCover", "personId": person, "faceId": face }), "person_not_found"),
            (json!({ "type": "setPersonCover", "personId": mine, "faceId": face }), "face_not_found"),
            (json!({ "type": "mergePeople", "personId": person, "otherIds": [other] }), "person_not_found"),
            (json!({ "type": "mergePeople", "personId": mine, "otherIds": [other] }), "person_not_found"),
            (json!({ "type": "createPerson", "personId": Uuid::now_v7(), "faces": ids(face) }), "faces_not_found"),
            (json!({ "type": "assignFaces", "personId": mine, "faces": ids(face) }), "faces_not_found"),
            (json!({ "type": "assignFaces", "personId": person, "faces": ids(own_face) }), "person_not_found"),
            (json!({ "type": "rejectFaces", "personId": person, "faces": ids(face) }), "faces_not_found"),
            (
                json!({ "type": "rejectFaces", "personId": person,
                    "faces": { "by": "photos", "personId": person, "assetIds": red } }),
                "person_not_found",
            ),
            (json!({ "type": "keepPeopleApart", "personId": mine, "otherId": other }), "person_not_found"),
            (json!({ "type": "undoPeopleEdit", "commandId": edit }), "edit_not_found"),
        ] {
            assert_eq!(refusal(&app, &carl, &body).await, (StatusCode::NOT_FOUND, code.to_owned()), "{body}");
        }
        assert_eq!(decisions(&app).await, before);
        let suggested = "UPDATE faces SET suggested_person_id = ?1, person_id = NULL WHERE id = ?2";
        app.sql(suggested, [person.to_string(), face.to_string()]).await;
        assert_eq!(
            get(&app, &carl, "/api/people/suggestions?scope=all").await.json(),
            json!({ "people": [], "faces": [], "alike": [] })
        );
    }

    /// A person without a name whose face is in `assets`.
    async fn shows(app: &TestApp, assets: &[Uuid]) -> Uuid {
        let person = Uuid::now_v7();
        for asset in assets {
            app.sql(
                "INSERT INTO people (id, library_id, created_at, seq) SELECT ?1, library_id, 0, 1 FROM assets \
                 WHERE id = ?2 ON CONFLICT DO NOTHING",
                [person.to_string(), asset.to_string()],
            )
            .await;
            app.sql(
                "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, \
                   model, person_id, created_at, seq) \
                 SELECT ?1, id, library_id, 0, 0, 1, 1, 1, 1, 1, 'm', ?2, 0, 1 FROM assets WHERE id = ?3",
                [Uuid::now_v7().to_string(), person.to_string(), asset.to_string()],
            )
            .await;
        }
        person
    }

    #[tokio::test]
    async fn the_timeline_shows_the_photos_of_a_person() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        let mut assets = Vec::new();
        for blob in 1..=4 {
            assets.push(add(&app, &anna, "personal", blob, Some(MAY + i64::from(blob))).await);
        }
        stack(&app, &assets[..2], assets[0]).await;
        let id = app.query_text("SELECT id FROM stacks").await;
        let person = shows(&app, &[assets[1], assets[2]]).await;
        command(&app, &anna, &json!({ "type": "setArchived", "assetIds": [assets[2]], "archived": true })).await;
        let month = format!("/api/timeline?scope=all&month=2024-05&person={person}");

        assert_eq!(ids_in(&app, &anna, &month).await, [assets[1]], "the stack shows as the photo with the person");
        assert_eq!(ids_in(&app, &anna, &format!("{month}&view=archive")).await, [assets[2]]);
        assert_eq!(ids_in(&app, &ben, &month).await, NONE);
        let buckets = get(&app, &anna, &format!("/api/timeline/buckets?scope=all&person={person}")).await.json();
        assert_eq!((buckets.as_array().map(Vec::len), &buckets[0]["count"]), (Some(1), &json!(1)));
        let stacked = get(&app, &anna, &format!("/api/timeline/stacks/{id}?scope=all&person={person}")).await.json();
        assert_eq!(stacked["assets"].as_array().map(Vec::len), Some(1));
        assert_eq!(get(&app, &anna, "/api/timeline/buckets?scope=all&person=anna").await.error(), "invalid_request");
    }

    #[tokio::test]
    async fn a_search_finds_the_photos_that_show_everyone_asked_for() {
        let app = TestApp::new();
        app.install_models();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        let dir = tempfile::tempdir().expect("directory");
        let mut assets = Vec::new();
        for colour in ["red", "darkred", "crimson"] {
            assets.push(indexed(&app, &anna, dir.path(), colour).await);
        }
        let own = indexed(&app, &ben, dir.path(), "red").await;
        let (one, other) = (shows(&app, &assets[..2]).await, shows(&app, &assets[1..]).await);
        let search = async |session: &Session, people: &[Uuid]| {
            let body = json!({ "text": "red", "scope": "all", "people": people });
            let response = app.send(request(Method::POST, "/api/search").session(session).json(&body)).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
            let mut found: Vec<Uuid> =
                response.json()["assets"].as_array().expect("assets").iter().map(id_of).collect();
            found.sort();
            found
        };

        assert_eq!(search(&anna, &[]).await, assets);
        assert_eq!(search(&anna, &[one]).await, assets[..2]);
        assert_eq!(search(&anna, &[one, other, one]).await, [assets[1]]);
        assert_eq!(search(&anna, &[one, Uuid::now_v7()]).await, NONE);
        assert_eq!(search(&ben, &[]).await, [own]);
        assert_eq!(search(&ben, &[one]).await, NONE);
        let many = json!({ "text": "red", "scope": "all", "people": vec![one; 11] });
        let response = app.send(request(Method::POST, "/api/search").session(&anna).json(&many)).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }

    #[tokio::test]
    async fn malformed_commands_about_people_are_refused() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
        let many: Vec<Uuid> = (0..1001).map(Uuid::from_u128).collect();
        for (body, code) in [
            (json!({ "type": "renamePerson", "personId": one, "name": "  " }), "invalid_person_name"),
            (json!({ "type": "renamePerson", "personId": one, "name": "a".repeat(101) }), "invalid_person_name"),
            (json!({ "type": "mergePeople", "personId": one, "otherIds": [] }), "invalid_request"),
            (json!({ "type": "mergePeople", "personId": one, "otherIds": [two, one] }), "invalid_request"),
            (json!({ "type": "mergePeople", "personId": one, "otherIds": many[..101] }), "invalid_request"),
            (json!({ "type": "keepPeopleApart", "personId": one, "otherId": one }), "invalid_request"),
            (
                json!({ "type": "createPerson", "personId": Uuid::from_u128(1),
                    "faces": { "by": "ids", "faceIds": [two] } }),
                "invalid_request",
            ),
            (
                json!({ "type": "assignFaces", "personId": one, "faces": { "by": "ids", "faceIds": [] } }),
                "invalid_request",
            ),
            (
                json!({ "type": "assignFaces", "personId": one, "faces": { "by": "ids", "faceIds": many } }),
                "invalid_request",
            ),
            (
                json!({ "type": "rejectFaces", "personId": one,
                    "faces": { "by": "photos", "personId": one, "assetIds": [] } }),
                "invalid_request",
            ),
            (json!({ "type": "rejectFaces", "personId": one, "faces": { "by": "name" } }), "invalid_request"),
        ] {
            assert_eq!(refusal(&app, &anna, &body).await, (StatusCode::BAD_REQUEST, code.to_owned()), "{body}");
        }
    }

    #[tokio::test]
    async fn merging_takes_everything_over_and_undoing_brings_everything_back() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        let blue = photos(&app, &anna, dir.path(), &["blue"], 3).await;
        let mut people = Vec::new();
        for photo in [red[0], lime[0], blue[0]] {
            people.push(first(&app, photo).await.expect("a person"));
        }
        let [red_person, lime_person, blue_person] = people[..] else { panic!("three people") };
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": lime_person, "name": "Anna" })).await;
        run(&app, &anna, &json!({ "type": "keepPeopleApart", "personId": lime_person, "otherId": blue_person })).await;
        run(&app, &anna, &json!({ "type": "keepPeopleApart", "personId": lime_person, "otherId": red_person })).await;
        let blue_face = faces_in(&app, &anna, blue[0]).await[0];
        let not_lime = json!({ "type": "rejectFaces", "personId": lime_person,
            "faces": { "by": "ids", "faceIds": [blue_face] } });
        run(&app, &anna, &not_lime).await;
        let before = decisions(&app).await;

        let merge = json!({ "type": "mergePeople", "personId": red_person, "otherIds": [lime_person, lime_person] });
        let edit = run(&app, &anna, &merge).await;

        let merged = (red_person, Some("Anna".to_owned()), false, 6);
        assert_eq!(list(&app, &anna, "all").await, [merged.clone(), (blue_person, None, false, 3)]);
        let after = decisions(&app).await;
        assert!(after.contains(&format!("[\"not\",\"{blue_face}\",\"{red_person}\"]")), "{after:?}");
        assert_eq!(after.iter().filter(|line| line.starts_with("[\"apart\"")).count(), 1, "from blue only");
        assert_eq!(get(&app, &anna, &format!("/api/people/{lime_person}")).await.error(), "person_not_found");
        recognised(&app).await;
        assert_eq!(list(&app, &anna, "all").await[0], merged, "the grouping leaves them together");

        run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;

        assert_eq!(decisions(&app).await, before);
        let again = json!({ "type": "undoPeopleEdit", "commandId": edit });
        assert_eq!(refusal(&app, &anna, &again).await, (StatusCode::NOT_FOUND, "edit_not_found".to_owned()));
    }

    #[tokio::test]
    async fn an_undo_leaves_alone_what_was_changed_since() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        let (person, other) = (first(&app, red[0]).await.expect("red"), first(&app, lime[0]).await.expect("lime"));
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": other, "name": "Lina" })).await;
        let edit = run(&app, &anna, &json!({ "type": "mergePeople", "personId": person, "otherIds": [other] })).await;
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": person, "name": "Mia" })).await;
        let moved = faces_in(&app, &anna, lime[2]).await;
        let third = Uuid::now_v7();
        let create = json!({ "type": "createPerson", "personId": third, "faces": { "by": "ids", "faceIds": moved } });
        run(&app, &anna, &create).await;

        run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;

        assert_eq!(first(&app, lime[2]).await, Some(third));
        assert_eq!(
            list(&app, &anna, "all").await,
            [
                (person, Some("Mia".to_owned()), false, 3),
                (other, Some("Lina".to_owned()), false, 2),
                (third, None, false, 1)
            ]
        );
    }

    #[tokio::test]
    async fn separating_photos_makes_a_person_of_their_own_that_is_not_suggested_as_the_old_one() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red", "lime"], 6).await;
        let person = first(&app, red[0]).await.expect("a person");
        stack(&app, &red[..2], red[0]).await;
        let before = decisions(&app).await;
        let split = Uuid::now_v7();

        let create = json!({ "type": "createPerson", "personId": split, "name": " Rosa ",
            "faces": { "by": "photos", "personId": person, "assetIds": [red[0], red[2]] } });
        let edit = run(&app, &anna, &create).await;
        recognised(&app).await;

        let mut of_split = Vec::new();
        for photo in &red {
            of_split.push(first(&app, *photo).await == Some(split));
        }
        assert_eq!(of_split, [true, true, true, false, false, false], "with the rest of the stack");
        let people = list(&app, &anna, "all").await;
        assert_eq!(people[0], (split, Some("Rosa".to_owned()), false, 2), "a stack counts once");
        let suggestions = get(&app, &anna, "/api/people/suggestions?scope=all").await.json();
        assert_eq!((&suggestions["faces"], &suggestions["alike"]), (&json!([]), &json!([])));
        let taken = refusal(&app, &anna, &create).await;
        assert_eq!(taken, (StatusCode::CONFLICT, "person_exists".to_owned()));

        run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;
        recognised(&app).await;
        assert_eq!(decisions(&app).await, before);
        let gone = refusal(&app, &anna, &create).await;
        assert_eq!(gone, (StatusCode::CONFLICT, "person_exists".to_owned()), "an id is used once");
    }

    #[tokio::test]
    async fn a_refused_face_is_not_given_back_and_an_assigned_one_stays() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 5).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        let (person, other) = (first(&app, red[0]).await.expect("red"), first(&app, lime[0]).await.expect("lime"));
        let of_red = |assets: &[Uuid]| json!({ "by": "photos", "personId": person, "assetIds": assets });
        let before = decisions(&app).await;

        let reject = json!({ "type": "rejectFaces", "personId": person, "faces": of_red(&red[..1]) });
        let rejected = run(&app, &anna, &reject).await;
        recognised(&app).await;
        assert_eq!(first(&app, red[0]).await, None);
        let assign = json!({ "type": "assignFaces", "personId": other, "faces": of_red(&red[1..4]) });
        let assigned = run(&app, &anna, &assign).await;
        recognised(&app).await;
        app.sql("UPDATE faces SET pending = 1", []).await;
        recognised(&app).await;

        assert_eq!(first(&app, red[0]).await, Some(other), "who now has faces like it");
        assert_eq!(first(&app, red[1]).await, Some(other));
        assert_eq!(refusal(&app, &anna, &reject).await, (StatusCode::NOT_FOUND, "faces_not_found".to_owned()));

        for edit in [assigned, rejected] {
            run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;
        }
        assert_eq!(decisions(&app).await, before);
    }

    /// Has the server give the faces of `photos` to `person` although they are somebody else's, as it did by mistake.
    async fn mistaken(app: &TestApp, photos: &[Uuid], person: Uuid) {
        for photo in photos {
            app.sql(
                "UPDATE faces SET person_id = ?1, suggested_person_id = NULL WHERE asset_id = ?2",
                [person.to_string(), photo.to_string()],
            )
            .await;
        }
    }

    #[tokio::test]
    async fn saying_that_a_face_is_not_the_person_has_those_like_it_go_too() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 4).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 4).await;
        let person = first(&app, red[0]).await.expect("red");
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": person, "name": "Rosa" })).await;
        mistaken(&app, &lime, person).await;
        // A user is sure about this one, right or not.
        app.sql("UPDATE faces SET by_hand = 1 WHERE asset_id = ?1", [lime[3].to_string()]).await;
        app.sql("DELETE FROM people WHERE id <> ?1", [person.to_string()]).await;
        recognised(&app).await;
        assert_eq!(first(&app, lime[1]).await, Some(person), "nobody doubts it yet");
        app.sql("UPDATE faces SET by_hand = 0 WHERE asset_id = ?1", [lime[3].to_string()]).await;

        let reject = json!({ "type": "rejectFaces", "personId": person,
            "faces": { "by": "photos", "personId": person, "assetIds": [lime[0]] } });
        run(&app, &anna, &reject).await;
        recognised(&app).await;

        for photo in &red {
            assert_eq!(first(&app, *photo).await, Some(person));
        }
        let other = first(&app, lime[0]).await.expect("somebody of their own");
        assert_ne!(other, person);
        for photo in &lime {
            assert_eq!(first(&app, *photo).await, Some(other));
        }
        assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE doubted = 1 OR pending = 1", []).await, 0);
    }

    #[tokio::test]
    async fn a_face_given_to_somebody_else_is_remembered_as_not_the_person_it_was() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 4).await;
        let (person, other) = (first(&app, red[0]).await.expect("red"), first(&app, lime[0]).await.expect("lime"));
        for (id, name) in [(person, "Rosa"), (other, "Lina")] {
            run(&app, &anna, &json!({ "type": "renamePerson", "personId": id, "name": name })).await;
        }
        mistaken(&app, &lime[..2], person).await;
        let before = decisions(&app).await;

        let assign = json!({ "type": "assignFaces", "personId": other,
            "faces": { "by": "photos", "personId": person, "assetIds": [lime[0]] } });
        let edit = run(&app, &anna, &assign).await;
        let face = faces_in(&app, &anna, lime[0]).await[0];
        assert!(decisions(&app).await.contains(&format!("[\"not\",\"{face}\",\"{person}\"]")));
        run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;
        assert_eq!(decisions(&app).await, before);
        run(&app, &anna, &assign).await;
        recognised(&app).await;

        assert_eq!(first(&app, lime[1]).await, Some(other), "the other mistake is put right along with it");
        assert_eq!(first(&app, red[1]).await, Some(person));
        let merge = json!({ "type": "mergePeople", "personId": person, "otherIds": [other] });
        run(&app, &anna, &merge).await;
        assert!(decisions(&app).await.iter().all(|line| !line.starts_with("[\"not\"")), "they are one after all");
    }

    #[tokio::test]
    async fn undoing_a_refusal_gives_back_what_went_with_it() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let person = first(&app, red[0]).await.expect("red");
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": person, "name": "Rosa" })).await;
        let reject = json!({ "type": "rejectFaces", "personId": person,
            "faces": { "by": "photos", "personId": person, "assetIds": [red[0]] } });
        let edit = run(&app, &anna, &reject).await;
        recognised(&app).await;
        app.sql(
            "UPDATE faces SET person_id = NULL, by_hand = 0, suggested_person_id = ?1 WHERE asset_id = ?2",
            [person.to_string(), red[1].to_string()],
        )
        .await;

        run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;
        recognised(&app).await;

        for photo in &red {
            assert_eq!(first(&app, *photo).await, Some(person));
        }
    }

    #[tokio::test]
    async fn faces_and_people_of_two_libraries_do_not_mix() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let own = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let shared = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        move_to(&app, &anna, &shared, "shared").await;
        recognised(&app).await;
        let (person, other) = (first(&app, own[0]).await.expect("own"), first(&app, shared[0]).await.expect("shared"));
        let (face, shared_face) = (faces_in(&app, &anna, own[0]).await[0], faces_in(&app, &anna, shared[0]).await[0]);
        let ids = |faces: &[Uuid]| json!({ "by": "ids", "faceIds": faces });
        for body in [
            json!({ "type": "mergePeople", "personId": person, "otherIds": [other] }),
            json!({ "type": "keepPeopleApart", "personId": person, "otherId": other }),
            json!({ "type": "assignFaces", "personId": person, "faces": ids(&[shared_face]) }),
            json!({ "type": "assignFaces", "personId": person, "faces": ids(&[face, shared_face]) }),
            json!({ "type": "rejectFaces", "personId": person, "faces": ids(&[shared_face]) }),
            json!({ "type": "createPerson", "personId": Uuid::now_v7(), "faces": ids(&[face, shared_face]) }),
        ] {
            assert_eq!(
                refusal(&app, &anna, &body).await,
                (StatusCode::CONFLICT, "another_library".to_owned()),
                "{body}"
            );
        }
        run(&app, &ben, &json!({ "type": "renamePerson", "personId": other, "name": "Lina" })).await;
        assert_eq!(list(&app, &anna, "shared").await, [(other, Some("Lina".to_owned()), false, 3)]);
    }

    #[tokio::test]
    async fn suggestions_wait_for_an_answer() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let lime = photos(&app, &anna, dir.path(), &["lime"], 3).await;
        let blue = photos(&app, &anna, dir.path(), &["blue"], 1).await;
        let (person, other) = (first(&app, red[0]).await.expect("red"), first(&app, lime[0]).await.expect("lime"));
        let face = faces_in(&app, &anna, blue[0]).await[0];
        app.sql("UPDATE faces SET suggested_person_id = ?1 WHERE id = ?2", [person.to_string(), face.to_string()])
            .await;
        app.sql(
            "INSERT INTO people_alike (person_id, other_id, similarity) VALUES (min(?1, ?2), max(?1, ?2), 0.6)",
            [person.to_string(), other.to_string()],
        )
        .await;
        let suggestions = async || get(&app, &anna, "/api/people/suggestions?scope=all").await.json();
        let count = async || get(&app, &anna, "/api/people?scope=all").await.json()["suggestionCount"].clone();

        assert_eq!(suggestions().await["faces"], json!([]), "nobody can say whether it is somebody without a name");
        assert_eq!(shown(&app, &anna, blue[0]).await["faces"][0]["suggestion"], json!(null));
        app.sql("UPDATE people SET name = 'Anna' WHERE id = ?1", [person.to_string()]).await;

        let open = suggestions().await;
        assert_eq!(
            open["faces"],
            json!([{ "personId": person, "count": 1, "faces": [{ "id": face, "assetId": blue[0] }] }])
        );
        assert_eq!(
            (open["alike"].as_array().map(Vec::len), open["people"].as_array().map(Vec::len)),
            (Some(1), Some(2))
        );
        assert_eq!(count().await, 2);
        assert_eq!(
            shown(&app, &anna, blue[0]).await["faces"][0]["suggestion"],
            json!({ "id": person, "name": "Anna", "hidden": false })
        );

        run(&app, &anna, &json!({ "type": "keepPeopleApart", "personId": other, "otherId": person })).await;
        let no = json!({ "type": "rejectFaces", "personId": person, "faces": { "by": "ids", "faceIds": [face] } });
        run(&app, &anna, &no).await;
        recognised(&app).await;
        assert_eq!(suggestions().await, json!({ "people": [], "faces": [], "alike": [] }));
        assert_eq!(count().await, 0);
    }

    #[tokio::test]
    async fn the_cover_is_the_chosen_face_as_long_as_it_can_be_shown() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 3).await;
        let person = first(&app, red[0]).await.expect("a person");
        let cover = async || get(&app, &anna, &format!("/api/people/{person}")).await.json()["coverFaceId"].clone();
        let mut chosen = Uuid::nil();
        for photo in &red {
            let face = faces_in(&app, &anna, *photo).await[0];
            if cover().await != json!(face) {
                chosen = face;
            }
        }
        run(&app, &anna, &json!({ "type": "setPersonCover", "personId": person, "faceId": chosen })).await;
        assert_eq!(cover().await, json!(chosen));
        assert_eq!(app.query_i64("SELECT by_hand FROM faces WHERE id = ?1", [chosen.to_string()]).await, 1);
        let mut photo = Uuid::nil();
        for candidate in red {
            if faces_in(&app, &anna, candidate).await[0] == chosen {
                photo = candidate;
            }
        }
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [photo] })).await;
        assert_ne!(cover().await, json!(chosen));
        command(&app, &anna, &json!({ "type": "restore", "assetIds": [photo] })).await;
        assert_eq!(cover().await, json!(chosen));
        let theirs = json!({ "type": "rejectFaces", "personId": person,
            "faces": { "by": "ids", "faceIds": [chosen] } });
        run(&app, &anna, &theirs).await;
        assert_ne!(cover().await, json!(chosen));
    }

    #[tokio::test]
    async fn a_face_is_cut_out_once_asked_for_and_goes_with_its_photo() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 2).await;
        let (face, other) = (faces_in(&app, &anna, red[0]).await[0], faces_in(&app, &anna, red[1]).await[0]);
        let (uri, other_uri) = (format!("/api/faces/{face}/thumbnail"), format!("/api/faces/{other}/thumbnail"));
        let cut_outs = |asset| std::fs::read_dir(app.state().derived().faces_dir(asset)).map_or(0, Iterator::count);
        assert_eq!(cut_outs(red[0]), 0);

        let response = get(&app, &anna, &uri).await;

        assert_eq!(
            (response.status, &response.headers[header::CONTENT_TYPE]),
            (StatusCode::OK, &"image/jpeg".parse().expect("type"))
        );
        assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(image::load_from_memory(&response.body).map(|image| image.width()).ok(), Some(256));
        assert_eq!(cut_outs(red[0]), 1);
        assert_eq!(get(&app, &anna, &other_uri).await.status, StatusCode::OK);

        std::fs::remove_file(app.state().derived().path(red[1], crate::derived::Rendition::Preview)).expect("removed");
        assert_eq!(get(&app, &anna, &other_uri).await.status, StatusCode::OK, "it is kept");
        std::fs::remove_dir_all(app.state().derived().faces_dir(red[1])).expect("removed");
        assert_eq!(get(&app, &anna, &other_uri).await.error(), "not_ready");

        for body in ["trash", "deletePermanently"] {
            command(&app, &anna, &json!({ "type": body, "assetIds": [red[0]] })).await;
        }
        run_now(app.state(), Job::RemoveFiles).await.expect("purged");
        assert_eq!(cut_outs(red[0]), 0);
        assert_eq!(get(&app, &anna, &uri).await.error(), "face_not_found");
    }
}
