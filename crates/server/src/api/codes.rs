use axum::extract::State;
use elea_protocol::{AssetCode, AssetCodes, AssetCodesQuery, ErrorBody, PhotoPoint};
use uuid::Uuid;

use super::texts::{point, within};
use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "show_asset_codes",
    path = "/api/assets/{id}/codes",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset"), AssetCodesQuery),
    responses(
        (status = OK, description = "The QR codes that show in the photo, for members of its library. Links and shared \
          albums show none", body = AssetCodes),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(query): Query<AssetCodesQuery>,
) -> Result<axum::Json<AssetCodes>, Error> {
    let original = query.original.unwrap_or(false);
    let (codes, shown) = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, id)? {
                return Err(Error::not_found("asset_not_found"));
            }
            Ok((db::codes::of(conn, id)?, if original { None } else { db::edits::rendering(conn, id)? }))
        })
        .await?;
    let codes = codes
        .into_iter()
        .map(|code| AssetCode {
            text: code.text,
            corners: code.corners.iter().map(|&corner| point(corner, shown.as_ref())).collect(),
        })
        .filter(|code| shown.is_none() || within(middle(&code.corners)))
        .collect();
    Ok(axum::Json(AssetCodes { codes }))
}

/// Of the corners of a code.
fn middle(corners: &[PhotoPoint]) -> PhotoPoint {
    let sum = corners
        .iter()
        .fold(PhotoPoint { x: 0.0, y: 0.0 }, |sum, corner| PhotoPoint { x: sum.x + corner.x, y: sum.y + corner.y });
    PhotoPoint { x: sum.x / 4.0, y: sum.y / 4.0 }
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::commands::edit_tests::{draw, set, turned};
    use crate::api::{command, link, move_to, share, shared_with};
    use crate::jobs::codes::tests::{poster, read_codes};
    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn codes(app: &TestApp, session: &Session, asset: Uuid, query: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/assets/{asset}/codes{query}")).session(session).empty()).await
    }

    /// What each code says, and whether its upper left corner is in the right and in the lower half.
    fn placed(body: &Value) -> Vec<(String, bool, bool)> {
        let mut placed: Vec<_> = body["codes"]
            .as_array()
            .expect("codes")
            .iter()
            .map(|code| {
                let corner = &code["corners"][0];
                let beyond = |axis: &str| corner[axis].as_f64().expect("a number") > 0.5;
                (code["text"].as_str().expect("text").to_owned(), beyond("x"), beyond("y"))
            })
            .collect();
        placed.sort();
        placed
    }

    #[tokio::test]
    async fn shows_what_the_codes_say_and_where_an_edit_moved_them() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let hostile = "javascript:alert(1)//\u{202e}gro.elpmaxe";
        let asset = poster(&app, &anna, dir.path(), &["left", hostile]).await;
        assert_eq!(codes(&app, &anna, asset, "").await.json(), json!({ "codes": [] }), "nobody has looked yet");
        read_codes(&app).await;

        let (left, right) = (("left".to_owned(), false, false), (hostile.to_owned(), true, false));
        assert_eq!(placed(&codes(&app, &anna, asset, "").await.json()), [right.clone(), left.clone()], "unchanged");

        command(&app, &anna, &set(asset, &turned(2))).await;
        draw(&app, asset).await;
        let over = [(hostile.to_owned(), false, true), ("left".to_owned(), true, true)];
        assert_eq!(placed(&codes(&app, &anna, asset, "").await.json()), over);
        assert_eq!(placed(&codes(&app, &anna, asset, "?original=true").await.json()), [right, left.clone()]);

        let mut cropped = turned(0);
        cropped["crop"] = json!({ "left": 0.0, "top": 0.0, "width": 0.5, "height": 1.0 });
        command(&app, &anna, &set(asset, &cropped)).await;
        draw(&app, asset).await;
        assert_eq!(placed(&codes(&app, &anna, asset, "").await.json()), [left], "the other one was cut away");
    }

    #[tokio::test]
    async fn only_members_of_the_library_see_codes() {
        let app = TestApp::new();
        let (anna, ben, carl) =
            (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("carl", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = poster(&app, &anna, dir.path(), &["secret"]).await;
        read_codes(&app).await;
        let not_found = (StatusCode::NOT_FOUND, "asset_not_found".to_owned());
        let refused = codes(&app, &ben, asset, "").await;
        assert_eq!((refused.status, refused.error()), not_found, "hers alone");
        move_to(&app, &anna, &[asset], "shared").await;
        assert_eq!(placed(&codes(&app, &ben, asset, "").await.json()).len(), 1);

        let album = Uuid::now_v7();
        command(&app, &anna, &json!({ "type": "createAlbum", "albumId": album, "name": "Bills" })).await;
        command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [asset] })).await;
        share(&app, &anna, album, &carl, "viewer").await;
        let refused = codes(&app, &carl, asset, "").await;
        assert_eq!((refused.status, refused.error()), not_found);
        let (_, token) = link(&app, &anna, album, &json!({})).await;
        let visitor = app.send(request(Method::GET, &format!("/api/assets/{asset}/codes")).empty()).await;
        assert_eq!(visitor.status, StatusCode::UNAUTHORIZED);
        for uri in
            [format!("/api/public/links/{token}/assets"), format!("/api/public/links/{token}/assets/{asset}/codes")]
        {
            let shown = app.send(request(Method::GET, &uri).empty()).await;
            assert!(!String::from_utf8_lossy(&shown.body).contains("secret"), "{uri}");
        }
        let unknown = codes(&app, &anna, asset, "?follow=true").await;
        assert_eq!((unknown.status, unknown.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
}
