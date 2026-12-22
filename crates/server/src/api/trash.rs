use axum::extract::State;
use elea_protocol::{ErrorBody, Paging, TrashPage};

use super::Window;
use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Query;
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "list_trash",
    path = "/api/trash",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(Paging),
    responses(
        (status = OK, description = "The assets in the trash of the user's libraries, most recently trashed first", body = TrashPage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<TrashPage>, Error> {
    let Window { offset, limit } = Window::of(paging)?;
    let now = db::now();
    let (assets, has_more) =
        state.store().read(move |conn| Ok::<_, Error>(db::trash::list(conn, auth.user, offset, limit, now)?)).await?;
    Ok(axum::Json(TrashPage { assets, has_more }))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::shared_with;
    use crate::db;
    use crate::testing::{Session, TestApp, request};

    const DAY: i64 = 24 * 60 * 60;

    async fn trash(app: &TestApp, session: &Session, query: &str) -> Value {
        let response = app.send(request(Method::GET, &format!("/api/trash{query}")).session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    #[tokio::test]
    async fn lists_the_trash_of_both_libraries_with_who_trashed_and_the_days_left() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (shared, own, kept) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[shared], "shared").await;
        command(&app, &ben, &json!({ "type": "trash", "assetIds": [shared] })).await;
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [own] })).await;
        let earlier = db::now() - 10 * DAY - 60;
        app.sql("UPDATE assets SET trashed_at = ?1, thumbhash = x'0102' WHERE id = ?2", (earlier, shared.to_string()))
            .await;

        let annas = trash(&app, &anna, "").await;
        let bens = trash(&app, &ben, "").await;

        let ids = |page: &Value| {
            page["assets"].as_array().expect("list").iter().map(|item| item["asset"]["id"].clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&annas), [json!(own), json!(shared)], "most recently trashed first");
        assert_eq!(ids(&bens), [json!(shared)], "only the user's libraries");
        assert_eq!(annas["hasMore"], false);
        let item = &annas["assets"][1];
        assert_eq!(item["trashedBy"], json!({ "id": ben.id, "name": "ben" }));
        assert_eq!(item["asset"]["trashedBy"], json!(ben.id));
        assert_eq!(item["asset"]["contributorId"], json!(anna.id));
        assert_eq!(item["asset"]["thumbhash"], "AQI=");
        assert_eq!(item["asset"]["resources"].as_array().map(Vec::len), Some(1));
        assert_eq!(item["daysLeft"], 20, "30 days less 10 days and a minute, rounded up");
        assert_eq!(annas["assets"][0]["daysLeft"], 30);
        assert!(ids(&annas).iter().all(|id| *id != json!(kept)));
    }

    #[tokio::test]
    async fn pages_through_the_trash() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut ids = Vec::new();
        for _ in 0..3 {
            ids.push(asset(&app, &anna).await);
        }
        command(&app, &anna, &json!({ "type": "trash", "assetIds": ids })).await;

        let first = trash(&app, &anna, "?limit=2").await;
        let rest = trash(&app, &anna, "?offset=2&limit=2").await;

        assert_eq!((first["assets"].as_array().map(Vec::len), &first["hasMore"]), (Some(2), &json!(true)));
        assert_eq!((rest["assets"].as_array().map(Vec::len), &rest["hasMore"]), (Some(1), &json!(false)));
        app.sql("UPDATE assets SET trashed_at = ?1", [db::now() - 40 * DAY]).await;
        assert_eq!(trash(&app, &anna, "").await["assets"][0]["daysLeft"], 0, "due, waiting for the purge");
        for query in ["?limit=0", "?limit=501", "?offset=-1", "?page=2", "?limit=x"] {
            let response = app.send(request(Method::GET, &format!("/api/trash{query}")).session(&anna).empty()).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{query}"
            );
        }
    }
}
