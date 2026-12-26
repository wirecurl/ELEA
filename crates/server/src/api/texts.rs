use axum::extract::State;
use elea_protocol::{AssetText, AssetTextLine, AssetTextQuery, AssetTextWord, CropArea, ErrorBody, PhotoPoint};
use uuid::Uuid;

use super::search::MAX_TEXT;
use crate::auth::Auth;
use crate::db;
use crate::db::edits::Rendering;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;
use crate::text::{self, Line};

#[utoipa::path(
    get,
    operation_id = "show_asset_text",
    path = "/api/assets/{id}/text",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset"), AssetTextQuery),
    responses(
        (status = OK, description = "What is written in the photo, for members of its library. Links and shared albums \
          show no text", body = AssetText),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_search_text`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(query): Query<AssetTextQuery>,
) -> Result<axum::Json<AssetText>, Error> {
    let find = query.find.unwrap_or_default();
    if find.chars().count() > MAX_TEXT {
        return Err(Error::bad_request("invalid_search_text", "the search text has at most 300 characters"));
    }
    let original = query.original.unwrap_or(false);
    let (lines, shown) = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, id)? {
                return Err(Error::not_found("asset_not_found"));
            }
            if !db::settings::text_recognition_enabled(conn)? {
                return Ok((Vec::new(), None));
            }
            let lines = db::texts::lines(conn, &[id])?.remove(&id).unwrap_or_default();
            Ok((lines, if original { None } else { db::edits::rendering(conn, id)? }))
        })
        .await?;
    Ok(axum::Json(AssetText { lines: placed(&lines, text::Query::new(&find).as_ref(), shown.as_ref()) }))
}

/// The lines where the picture `shown` has them, or the file without one, with what is left of them there.
fn placed(lines: &[Line], query: Option<&text::Query>, shown: Option<&Rendering>) -> Vec<AssetTextLine> {
    let found = query.map(|query| query.found(lines)).unwrap_or_default();
    let mut placed = Vec::new();
    // Whether a line before in the same row still shows.
    let mut row_shows = false;
    for (at, line) in lines.iter().enumerate() {
        let corners = line.corners.map(|corner| point(corner, shown));
        let words: Vec<AssetTextWord> = line
            .text
            .split_whitespace()
            .zip(&line.words)
            .enumerate()
            .filter(|(_, (_, [start, end]))| shown.is_none() || within(middle(&corners, f64::midpoint(*start, *end))))
            .map(|(word, (text, &[start, end]))| AssetTextWord {
                text: text.to_owned(),
                start,
                end,
                found: found.contains(&(at, word)),
            })
            .collect();
        row_shows &= line.goes_on;
        if words.is_empty() {
            continue;
        }
        placed.push(AssetTextLine { corners: corners.to_vec(), words, goes_on: row_shows });
        row_shows = true;
    }
    placed
}

pub(super) fn point([x, y]: [f64; 2], shown: Option<&Rendering>) -> PhotoPoint {
    let Some(shown) = shown else { return PhotoPoint { x, y } };
    let spot = CropArea { left: x, top: y, width: 0.0, height: 0.0 };
    let CropArea { left, top, .. } = shown.settings.place_of(spot, shown.source_width, shown.source_height);
    PhotoPoint { x: left, y: top }
}

/// The point on the middle of the line that far along it.
fn middle(corners: &[PhotoPoint; 4], along: f64) -> PhotoPoint {
    let [start, end, below_end, below_start] = corners;
    let between = |start: f64, end: f64| start + (end - start) * along;
    PhotoPoint {
        x: between(f64::midpoint(start.x, below_start.x), f64::midpoint(end.x, below_end.x)),
        y: between(f64::midpoint(start.y, below_start.y), f64::midpoint(end.y, below_end.y)),
    }
}

pub(super) fn within(point: PhotoPoint) -> bool {
    (0.0..=1.0).contains(&point.x) && (0.0..=1.0).contains(&point.y)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::commands::edit_tests::{draw, set, turned};
    use crate::api::{command, link, listed_albums, move_to, share, shared_with};
    use crate::jobs::texts::tests::{page, recognised};
    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn text(app: &TestApp, session: &Session, asset: Uuid, query: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/assets/{asset}/text{query}")).session(session).empty()).await
    }

    /// The words of each line, those that are found in brackets.
    fn words(body: &Value) -> Vec<String> {
        let word = |word: &Value| {
            let text = word["text"].as_str().expect("text");
            if word["found"] == true { format!("[{text}]") } else { text.to_owned() }
        };
        let line = |line: &Value| {
            let words: Vec<String> = line["words"].as_array().expect("words").iter().map(word).collect();
            words.join(" ")
        };
        body["lines"].as_array().expect("lines").iter().map(line).collect()
    }

    /// Whether the text of the first line begins at that place, give or take the blur of the tiny detector.
    fn begins_at(body: &Value, x: f64, y: f64) -> bool {
        let corners = &body["lines"][0]["corners"];
        let middle =
            |axis: &str| f64::midpoint(corners[0][axis].as_f64().expect("a"), corners[3][axis].as_f64().expect("b"));
        (middle("x") - x).abs() < 0.03 && (middle("y") - y).abs() < 0.03
    }

    #[tokio::test]
    async fn shows_the_lines_at_their_place_and_marks_what_is_looked_for() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = page(&app, &anna, dir.path(), &["LATTE 2,19", "TÜRE"]).await;
        assert_eq!(text(&app, &anna, asset, "").await.json(), json!({ "lines": [] }), "nobody has read it yet");
        recognised(&app).await;

        let body = text(&app, &anna, asset, "").await.json();

        assert_eq!(words(&body), ["LATTE 2,19", "TÜRE"]);
        assert!(begins_at(&body, 40.0 / 640.0, 50.0 / 480.0), "{body}");
        let first = &body["lines"][0]["words"];
        assert!(first[0]["end"].as_f64() < first[1]["start"].as_f64());
        let found = async |find: &str| words(&text(&app, &anna, asset, &format!("?find={find}")).await.json());
        assert_eq!(found("t%C3%BCre%202.19").await, ["LATTE [2,19]", "[TÜRE]"]);
        assert_eq!(found("%20").await, ["LATTE 2,19", "TÜRE"]);
        app.sql("UPDATE settings SET text_recognition_enabled = 0", []).await;
        assert_eq!(found("").await, Vec::<String>::new(), "turned off, nothing is shown");
    }

    #[tokio::test]
    async fn text_turns_with_the_photo_and_a_crop_takes_words_away() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = page(&app, &anna, dir.path(), &["LATTE 2,19", "TÜRE"]).await;
        recognised(&app).await;

        command(&app, &anna, &set(asset, &turned(1))).await;
        let body = text(&app, &anna, asset, "").await.json();
        assert!(begins_at(&body, 40.0 / 640.0, 50.0 / 480.0), "until the edit is drawn: {body}");
        draw(&app, asset).await;
        let body = text(&app, &anna, asset, "").await.json();
        assert_eq!(words(&body), ["LATTE 2,19", "TÜRE"]);
        assert!(begins_at(&body, 1.0 - 50.0 / 480.0, 40.0 / 640.0), "{body}");
        let original = text(&app, &anna, asset, "?original=true").await.json();
        assert!(begins_at(&original, 40.0 / 640.0, 50.0 / 480.0), "{original}");

        let mut cropped = turned(0);
        cropped["crop"] = json!({ "left": 0.4, "top": 0.0, "width": 0.6, "height": 1.0 });
        command(&app, &anna, &set(asset, &cropped)).await;
        draw(&app, asset).await;
        assert_eq!(words(&text(&app, &anna, asset, "").await.json()), ["2,19"]);
        assert_eq!(words(&text(&app, &anna, asset, "?original=true").await.json()), ["LATTE 2,19", "TÜRE"]);
    }

    #[tokio::test]
    async fn only_members_of_the_library_see_text() {
        let app = TestApp::new();
        app.install_text_models();
        let (anna, ben, carl) =
            (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("carl", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = page(&app, &anna, dir.path(), &["LATTE"]).await;
        recognised(&app).await;
        assert_eq!(text(&app, &ben, asset, "").await.status, StatusCode::NOT_FOUND, "hers alone");
        move_to(&app, &anna, &[asset], "shared").await;
        assert_eq!(words(&text(&app, &ben, asset, "").await.json()), ["LATTE"]);

        let album = Uuid::now_v7();
        command(&app, &anna, &json!({ "type": "createAlbum", "albumId": album, "name": "Bills" })).await;
        command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [asset] })).await;
        share(&app, &anna, album, &carl, "viewer").await;
        assert!(listed_albums(&app, &carl).await.to_string().contains("Bills"));
        let refused = text(&app, &carl, asset, "").await;
        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        let search = request(Method::POST, "/api/search").session(&carl);
        let found = app.send(search.json(&json!({ "text": "latte", "scope": "all" }))).await;
        assert_eq!((found.status, found.error()), (StatusCode::CONFLICT, "search_not_ready".to_owned()), "no hit");

        let (_, token) = link(&app, &anna, album, &json!({})).await;
        let visitor = app.send(request(Method::GET, &format!("/api/assets/{asset}/text")).empty()).await;
        assert_eq!(visitor.status, StatusCode::UNAUTHORIZED);
        for uri in [
            format!("/api/public/links/{token}"),
            format!("/api/public/links/{token}/assets"),
            format!("/api/public/links/{token}/assets/{asset}/text"),
        ] {
            let shown = app.send(request(Method::GET, &uri).empty()).await;
            assert!(!String::from_utf8_lossy(&shown.body).to_lowercase().contains("latte"), "{uri}");
        }
        for uri in [format!("/api/albums/{album}/assets"), format!("/api/albums/{album}/assets/{asset}/text")] {
            let shown = app.send(request(Method::GET, &uri).session(&carl).empty()).await;
            assert!(!String::from_utf8_lossy(&shown.body).to_lowercase().contains("latte"), "{uri}");
        }
    }

    #[tokio::test]
    async fn refuses_queries_it_does_not_understand() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let unknown = Uuid::now_v7();
        assert_eq!(text(&app, &anna, unknown, "").await.status, StatusCode::NOT_FOUND);
        let long = text(&app, &anna, unknown, &format!("?find={}", "a".repeat(301))).await;
        assert_eq!((long.status, long.error()), (StatusCode::BAD_REQUEST, "invalid_search_text".to_owned()));
        let unknown = text(&app, &anna, unknown, "?language=de").await;
        assert_eq!((unknown.status, unknown.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
}
