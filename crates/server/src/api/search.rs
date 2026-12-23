use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use elea_media::MediaKind;
use elea_protocol::{
    AssetKind, ErrorBody, FoundText, Paging, PictureSearch, SearchQuery, SearchResults, TimelineAsset,
};
use time::Date;
use uuid::Uuid;

use super::Window;
use crate::auth::Auth;
use crate::db;
use crate::db::timeline::{Bounds, Filter, Libraries};
use crate::error::Error;
use crate::extract::Json;
use crate::jobs::search::{refresh, repair};
use crate::ml::Failure;
use crate::search::Scope;
use crate::state::AppState;
use crate::text;

/// The longest search text, in characters.
pub(super) const MAX_TEXT: usize = 300;
/// How many of the closest assets are scored exactly.
const CANDIDATES: usize = 1000;
/// How many assets are found by their text, the newest ones.
const TEXTS: i64 = 1000;
/// The most people a search asks for at once.
const MAX_PEOPLE: usize = 10;

#[utoipa::path(
    post,
    path = "/api/search",
    operation_id = "search",
    tag = "search",
    security(("session" = []), ("device" = [])),
    request_body = SearchQuery,
    responses(
        (status = OK, description = "The assets of the scope that say or show what the text describes and pass the \
          filters, the best match first. While one of the two cannot be searched, those the other finds", body = SearchResults),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_search_text` or `invalid_date_range`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "No text was found, and `search_disabled`, or `search_not_ready` while the model is \
          not in place",
          body = ErrorBody),
        (status = SERVICE_UNAVAILABLE, description = "No text was found, and `search_unavailable`: the model cannot run now", body = ErrorBody),
    )
)]
pub(super) async fn search(
    State(state): State<AppState>,
    auth: Auth,
    Json(query): Json<SearchQuery>,
) -> Result<axum::Json<SearchResults>, Error> {
    let text = query.text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT {
        return Err(Error::bad_request("invalid_search_text", "the search text has 1 to 300 characters"));
    }
    if query.people.len() > MAX_PEOPLE {
        return Err(Error::invalid_request("people holds at most 10 ids"));
    }
    let people: HashSet<Uuid> = query.people.iter().copied().collect();
    let window = Window::of(Paging { offset: query.offset, limit: query.limit })?;
    if query.from.zip(query.to).is_some_and(|(from, to)| from > to) {
        return Err(Error::bad_request("invalid_date_range", "the first day comes after the last"));
    }
    let bounds = Bounds {
        kind: query.kind.map(|kind| match kind {
            AssetKind::Image => MediaKind::Image,
            AssetKind::Video => MediaKind::Video,
        }),
        from: query.from.map(midnight),
        before: query.to.and_then(Date::next_day).map(midnight),
    };
    let filter = Filter {
        archived: query.archived,
        favourites: query.favourites,
        place: query.place,
        people: people.into_iter().collect(),
    };
    let vector = match embedded(&state, text).await? {
        Ok(vector) => {
            refresh(&state).await?;
            Ok(vector)
        }
        Err(missing) => Err(missing),
    };
    let pictures = vector.as_ref().err().copied().unwrap_or_default();
    let words = text::Query::new(text);
    let (index, set) = (Arc::clone(state.search().index()), state.search().set());
    let results = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            let words = if db::settings::text_recognition_enabled(conn)? { words } else { None };
            let saying = |beginnings: bool| match &words {
                Some(words) => {
                    db::timeline::saying(conn, libraries, &filter, bounds, words.expression(beginnings), TEXTS)
                }
                None => Ok(Vec::new()),
            };
            let (whole, begun) = (saying(false)?, saying(true)?);
            let similar = match &vector {
                Ok(vector) => {
                    let scope = Scope {
                        libraries: libraries.ids(),
                        kind: bounds.kind,
                        favourites: filter.favourites,
                        archived: filter.archived,
                        place: filter.place,
                        placed: (bounds.from, bounds.before),
                        assets: db::timeline::showing(conn, &filter)?,
                    };
                    let ids: Vec<Uuid> =
                        index.scan(vector, &scope, CANDIDATES).into_iter().map(|(asset, _)| asset).collect();
                    let assets = db::timeline::matching(conn, libraries, &filter, bounds, &ids)?;
                    rank(assets, &db::embeddings::vectors(conn, set.id, &ids)?, vector, set.threshold)
                }
                Err(_) => Vec::new(),
            };
            let said: HashSet<Uuid> = whole.iter().chain(&begun).map(|asset| asset.id).collect();
            let found = arranged(whole, begun, similar);
            let total = u32::try_from(found.len()).map_err(Error::internal)?;
            let offset = usize::try_from(window.offset).unwrap_or(usize::MAX);
            let assets: Vec<TimelineAsset> = found.into_iter().skip(offset).take(usize::from(window.limit)).collect();
            let ids: Vec<Uuid> = assets.iter().map(|asset| asset.id).filter(|id| said.contains(id)).collect();
            let lines = db::texts::lines(conn, &ids)?;
            let texts = ids
                .into_iter()
                .filter_map(|id| {
                    let rows = text::excerpt(words.as_ref()?, lines.get(&id)?);
                    Some(FoundText { asset_id: id, rows })
                })
                .collect();
            Ok::<_, Error>(SearchResults { assets, total, texts, pictures })
        })
        .await?;
    match pictures {
        PictureSearch::Searched => Ok(axum::Json(results)),
        _ if results.total > 0 => Ok(axum::Json(results)),
        PictureSearch::Disabled => Err(disabled()),
        PictureSearch::NotReady => Err(Error::conflict("search_not_ready", "the search model is not in place yet")),
        PictureSearch::Unavailable => {
            Err(Error::client(StatusCode::SERVICE_UNAVAILABLE, "search_unavailable", "the search model cannot run now"))
        }
    }
}

/// The embedding of `text`, or why what photos show cannot be searched.
async fn embedded(state: &AppState, text: &str) -> Result<Result<Arc<[f32]>, PictureSearch>, Error> {
    if !state.store().read(|conn| Ok::<_, Error>(db::settings::smart_search_enabled(conn)?)).await? {
        return Ok(Err(PictureSearch::Disabled));
    }
    let search = state.search();
    if !search.models().ready() {
        return Ok(Err(PictureSearch::NotReady));
    }
    match search.embed_text(text).await {
        Ok(vector) => Ok(Ok(vector)),
        Err(failure) => {
            if matches!(failure, Failure::ModelDamaged(_)) {
                repair(state).await?;
            }
            tracing::error!(error = %failure, "cannot embed a search text");
            Ok(Err(PictureSearch::Unavailable))
        }
    }
}

/// Every asset and stack once: those that say every word, then those that look similar, then those with words that
/// only begin like it. Without a whole word the beginnings are what somebody typing means, so they come first.
fn arranged(whole: Vec<TimelineAsset>, begun: Vec<TimelineAsset>, similar: Vec<TimelineAsset>) -> Vec<TimelineAsset> {
    let [first, second, third] = if whole.is_empty() { [begun, similar, whole] } else { [whole, similar, begun] };
    let (mut assets, mut stacks) = (HashSet::new(), HashSet::new());
    let mut found: Vec<TimelineAsset> = first.into_iter().chain(second).chain(third).collect();
    found.retain(|asset| assets.insert(asset.id) && asset.stack.as_ref().is_none_or(|stack| stacks.insert(stack.id)));
    found
}

pub(super) fn disabled() -> Error {
    Error::conflict("search_disabled", "smart search is turned off")
}

/// The start of `day` as the timeline places assets: local wall-clock time read as UTC.
fn midnight(day: Date) -> i64 {
    day.midnight().assume_utc().unix_timestamp()
}

/// The assets whose embedding is at least `threshold` similar to `query`, the most similar first, a stack by its most
/// similar asset.
fn rank(
    assets: Vec<TimelineAsset>,
    vectors: &HashMap<Uuid, Vec<f32>>,
    query: &[f32],
    threshold: f32,
) -> Vec<TimelineAsset> {
    let mut scored: Vec<(f32, TimelineAsset)> = assets
        .into_iter()
        .filter_map(|asset| {
            let vector = vectors.get(&asset.id)?;
            let score: f32 = vector.iter().zip(query).map(|(a, b)| a * b).sum();
            (score >= threshold).then_some((score, asset))
        })
        .collect();
    scored.sort_by(|(a, first), (b, second)| b.total_cmp(a).then(first.id.cmp(&second.id)));
    let mut stacks = HashSet::new();
    scored
        .into_iter()
        .filter(|(_, asset)| asset.stack.as_ref().is_none_or(|stack| stacks.insert(stack.id)))
        .map(|(_, asset)| asset)
        .collect()
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::{MAX_TEXT, arranged, rank};
    use crate::api::{command, move_to, shared_with};
    use crate::jobs::search::tests::indexed;
    use crate::jobs::texts::tests::{page, recognised};
    use crate::testing::{Session, TestApp, TestResponse, request};

    const NONE: [Uuid; 0] = [];

    async fn search(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::POST, "/api/search").session(session).json(body)).await
    }

    /// The assets found for `text` with the filters in `more`, best first.
    async fn found(app: &TestApp, session: &Session, text: &str, more: &Value) -> Vec<Uuid> {
        let mut body = json!({ "text": text, "scope": "all" });
        body.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
        let response = search(app, session, &body).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        let json = response.json();
        let assets: Vec<Uuid> = json["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .map(|asset| asset["id"].as_str().expect("id").parse().expect("uuid"))
            .collect();
        assert_eq!(json["total"], json!(assets.len()), "one page");
        assets
    }

    #[tokio::test]
    async fn finds_what_the_photos_show_in_the_libraries_the_user_sees_and_nowhere_else() {
        let app = TestApp::new();
        app.install_models();
        let (anna, ben, carl) =
            (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("carl", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = indexed(&app, &anna, dir.path(), "red").await;
        let blue = indexed(&app, &anna, dir.path(), "blue").await;
        let shared = indexed(&app, &ben, dir.path(), "darkred").await;
        assert_eq!(move_to(&app, &ben, &[shared], "shared").await.status, StatusCode::NO_CONTENT);
        let bens = indexed(&app, &ben, dir.path(), "crimson").await;
        let carls = indexed(&app, &carl, dir.path(), "firebrick").await;

        let mut both = found(&app, &anna, "red", &json!({})).await;
        both.sort();
        let mut expected = vec![red, shared];
        expected.sort();
        assert_eq!(both, expected);
        assert_eq!(found(&app, &anna, "red", &json!({ "scope": "personal" })).await, [red]);
        assert_eq!(found(&app, &anna, "red", &json!({ "scope": "shared" })).await, [shared]);
        assert_eq!(found(&app, &anna, "Blue!", &json!({})).await, [blue]);
        assert_eq!(found(&app, &anna, "green", &json!({})).await, NONE);
        assert_eq!(found(&app, &carl, "red", &json!({})).await, [carls]);
        let mut bens_view = found(&app, &ben, "red", &json!({})).await;
        bens_view.sort();
        let mut expected = vec![shared, bens];
        expected.sort();
        assert_eq!(bens_view, expected);
    }

    #[tokio::test]
    async fn the_filters_narrow_the_results_like_the_timeline() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (red, darkred) =
            (indexed(&app, &anna, dir.path(), "red").await, indexed(&app, &anna, dir.path(), "darkred").await);
        let crimson = indexed(&app, &anna, dir.path(), "crimson").await;
        command(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [red], "favourite": true })).await;
        command(&app, &anna, &json!({ "type": "setArchived", "assetIds": [darkred, crimson], "archived": true })).await;
        command(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [crimson], "favourite": true })).await;
        app.sql("UPDATE sequence SET value = value + 1", []).await;
        app.sql(
            "UPDATE assets SET captured_local = 1714521600, captured_nanos = 0, capture_source = 'local', \
             seq = (SELECT value FROM sequence) \
             WHERE id = ?1",
            [darkred.to_string()],
        )
        .await;

        assert_eq!(found(&app, &anna, "red", &json!({})).await, [red]);
        assert_eq!(found(&app, &anna, "red", &json!({ "favourites": true })).await, [red]);
        assert_eq!(found(&app, &anna, "red", &json!({ "archived": true, "favourites": true })).await, [crimson]);
        let archived = found(&app, &anna, "red", &json!({ "archived": true })).await;
        assert_eq!(archived.len(), 2);
        assert_eq!(found(&app, &anna, "red", &json!({ "kind": "video" })).await, NONE);
        assert_eq!(found(&app, &anna, "red", &json!({ "kind": "image" })).await, [red]);
        let may = json!({ "archived": true, "from": "2024-05-01", "to": "2024-05-01" });
        assert_eq!(found(&app, &anna, "red", &may).await, [darkred]);
        let june = json!({ "archived": true, "from": "2024-05-02" });
        assert_eq!(found(&app, &anna, "red", &june).await, [crimson]);
        let april = json!({ "archived": true, "to": "2024-04-30" });
        assert_eq!(found(&app, &anna, "red", &april).await, NONE);
    }

    #[tokio::test]
    async fn pages_through_the_results_and_leaves_out_the_trash() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        for colour in ["red", "darkred", "crimson"] {
            indexed(&app, &anna, dir.path(), colour).await;
        }
        let all = found(&app, &anna, "red", &json!({})).await;
        assert_eq!(all.len(), 3);

        let page = search(&app, &anna, &json!({ "text": "red", "scope": "all", "offset": 1, "limit": 1 })).await.json();
        assert_eq!((page["total"].clone(), page["assets"][0]["id"].clone()), (json!(3), json!(all[1])));
        assert_eq!(page["assets"].as_array().map(Vec::len), Some(1));

        command(&app, &anna, &json!({ "type": "trash", "assetIds": [all[0]] })).await;
        assert_eq!(found(&app, &anna, "red", &json!({})).await, all[1..]);
        command(&app, &anna, &json!({ "type": "restore", "assetIds": [all[0]] })).await;
        assert_eq!(found(&app, &anna, "red", &json!({})).await, all);
    }

    #[tokio::test]
    async fn says_why_it_cannot_search() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let red = json!({ "text": "red", "scope": "all" });

        let response = search(&app, &anna, &red).await;
        assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "search_not_ready".to_owned()));
        app.install_models();
        app.sql("UPDATE settings SET smart_search_enabled = 0", []).await;
        let response = search(&app, &anna, &red).await;
        assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "search_disabled".to_owned()));
        app.sql("UPDATE settings SET smart_search_enabled = 1", []).await;
        let textual = app.state().derived().models_dir().join("textual.onnx");
        let mut bytes = std::fs::read(&textual).expect("read");
        bytes[10] ^= 1;
        std::fs::write(&textual, bytes).expect("damage");
        let response = search(&app, &anna, &red).await;
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::SERVICE_UNAVAILABLE, "search_unavailable".to_owned())
        );
        assert!(!textual.exists(), "a damaged model is removed to be downloaded again");
        assert_eq!(app.query_text("SELECT kind FROM jobs WHERE kind = 'download_models'").await, "download_models");
    }

    /// The rows of the asset at `at` in the results, with what was found in brackets.
    fn rows(results: &Value, at: usize) -> Vec<String> {
        let part = |part: &Value| {
            let text = part["text"].as_str().expect("text");
            if part["found"] == true { format!("[{text}]") } else { text.to_owned() }
        };
        let id = &results["assets"][at]["id"];
        let text = results["texts"].as_array().expect("texts").iter().find(|text| text["assetId"] == *id);
        text.map_or(Vec::new(), |text| {
            let rows = text["rows"].as_array().expect("rows").iter();
            rows.map(|row| row["parts"].as_array().expect("parts").iter().map(part).collect()).collect()
        })
    }

    #[tokio::test]
    async fn photos_are_found_by_what_they_say_and_the_results_tell_it() {
        let app = TestApp::new();
        app.install_models();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let older = page(&app, &anna, dir.path(), &["NETTO 2,19", "TANNE"]).await;
        let newer = page(&app, &anna, dir.path(), &["ROT", "NETTO ROT"]).await;
        recognised(&app).await;

        let netto = search(&app, &anna, &json!({ "text": "Netto", "scope": "all" })).await.json();
        assert_eq!(netto["pictures"], "searched");
        assert_eq!(
            (rows(&netto, 0), rows(&netto, 1)),
            (vec!["[NETTO] ROT".to_owned()], vec!["[NETTO] 2,19".to_owned()])
        );
        assert_eq!(found(&app, &anna, "Netto", &json!({})).await, [newer, older]);
        assert_eq!(found(&app, &anna, "netto tanne", &json!({})).await, [older], "every word has to be there");
        assert_eq!(found(&app, &anna, "2.19", &json!({})).await, [older]);
        assert_eq!(found(&app, &anna, "tan", &json!({})).await, [older], "a beginning");
        assert_eq!(found(&app, &anna, "anne", &json!({})).await, NONE, "not the middle of a word");
        assert_eq!(found(&app, &anna, "netto", &json!({ "kind": "video" })).await, NONE);
        assert_eq!(found(&app, &anna, "netto", &json!({ "favourites": true })).await, NONE);
        let second = search(&app, &anna, &json!({ "text": "netto", "scope": "all", "offset": 1 })).await.json();
        assert_eq!((&second["total"], second["texts"].as_array().map(Vec::len)), (&json!(2), Some(1)), "of this page");

        app.sql("UPDATE settings SET text_recognition_enabled = 0", []).await;
        assert_eq!(found(&app, &anna, "netto", &json!({})).await, NONE);
    }

    #[tokio::test]
    async fn text_is_found_in_the_libraries_the_user_sees_and_nowhere_else() {
        let app = TestApp::new();
        app.install_models();
        app.install_text_models();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let hers = page(&app, &anna, dir.path(), &["NETTO"]).await;
        let shared = page(&app, &anna, dir.path(), &["NETTO"]).await;
        move_to(&app, &anna, &[shared], "shared").await;
        recognised(&app).await;

        assert_eq!(found(&app, &anna, "netto", &json!({})).await, [shared, hers]);
        assert_eq!(found(&app, &anna, "netto", &json!({ "scope": "personal" })).await, [hers]);
        assert_eq!(found(&app, &ben, "netto", &json!({})).await, [shared]);
        assert_eq!(found(&app, &ben, "netto", &json!({ "scope": "personal" })).await, NONE);
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [shared] })).await;
        assert_eq!(found(&app, &ben, "netto", &json!({})).await, NONE);
    }

    #[tokio::test]
    async fn text_is_found_while_pictures_cannot_be_searched() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        page(&app, &anna, dir.path(), &["NETTO"]).await;
        recognised(&app).await;
        let netto = json!({ "text": "netto", "scope": "all" });

        let response = search(&app, &anna, &netto).await;
        assert_eq!((response.status, &response.json()["pictures"]), (StatusCode::OK, &json!("notReady")));
        app.sql("UPDATE settings SET smart_search_enabled = 0", []).await;
        let response = search(&app, &anna, &netto).await;
        assert_eq!((response.status, &response.json()["pictures"]), (StatusCode::OK, &json!("disabled")));
        assert_eq!(response.json()["total"], 1);
        let nothing = search(&app, &anna, &json!({ "text": "brutto", "scope": "all" })).await;
        assert_eq!((nothing.status, nothing.error()), (StatusCode::CONFLICT, "search_disabled".to_owned()));
    }

    #[tokio::test]
    async fn refuses_bad_queries_and_visitors_without_an_account() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;

        for (body, code) in [
            (json!({ "text": "  ", "scope": "all" }), "invalid_search_text"),
            (json!({ "text": "a".repeat(MAX_TEXT + 1), "scope": "all" }), "invalid_search_text"),
            (json!({ "text": "red", "scope": "all", "from": "2024-05-02", "to": "2024-05-01" }), "invalid_date_range"),
            (json!({ "text": "red", "scope": "all", "limit": 0 }), "invalid_request"),
            (json!({ "text": "red", "scope": "all", "from": "May" }), "invalid_request"),
            (json!({ "text": "red", "scope": "all", "user": "ben" }), "invalid_request"),
            (json!({ "text": "red" }), "invalid_request"),
        ] {
            let response = search(&app, &anna, &body).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{body}");
        }
        assert_eq!(found(&app, &anna, &"a".repeat(MAX_TEXT), &json!({})).await, NONE);

        let body = json!({ "text": "red", "scope": "all" });
        let anonymous = app.send(request(Method::POST, "/api/search").json(&body)).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        let link_visitor =
            app.send(request(Method::POST, "/api/search").header("cookie", "elea_link=a.b").json(&body)).await;
        assert_eq!(link_visitor.status, StatusCode::UNAUTHORIZED, "album links never reach search");
    }

    /// An asset, those with a stack in the same one.
    fn asset(id: u128, stacked: bool) -> elea_protocol::TimelineAsset {
        let stack = stacked.then(|| json!({ "id": Uuid::from_u128(99), "size": 2 }));
        serde_json::from_value(json!({
            "id": Uuid::from_u128(id), "libraryId": Uuid::nil(), "contributorId": Uuid::nil(), "kind": "image",
            "aspectRatio": 1.0, "thumbhash": null, "capture": null, "durationMs": null, "favourite": false,
            "livePhoto": false, "raw": false, "stack": stack,
        }))
        .expect("an asset")
    }

    #[test]
    fn ranks_by_similarity_and_shows_a_stack_by_its_best_match() {
        let vectors = [(1, [0.6, 0.8]), (2, [1.0, 0.0]), (3, [0.8, 0.6]), (4, [0.0, 1.0])]
            .into_iter()
            .map(|(id, vector)| (Uuid::from_u128(id), vector.to_vec()))
            .collect();
        let assets = vec![asset(1, true), asset(2, false), asset(3, true), asset(4, false), asset(5, false)];

        let ranked: Vec<Uuid> = rank(assets, &vectors, &[1.0, 0.0], 0.5).into_iter().map(|asset| asset.id).collect();

        assert_eq!(ranked, [Uuid::from_u128(2), Uuid::from_u128(3)]);
    }

    #[test]
    fn whole_words_come_first_and_beginnings_last_unless_there_is_nothing_else() {
        let order = |whole: &[u128], begun: &[u128], similar: &[u128]| -> Vec<u128> {
            // Four and five are in a stack.
            let assets = |ids: &[u128]| ids.iter().map(|&id| asset(id, id == 4 || id == 5)).collect();
            arranged(assets(whole), assets(begun), assets(similar)).iter().map(|asset| asset.id.as_u128()).collect()
        };
        assert_eq!(order(&[1], &[1, 2], &[2, 3, 1]), [1, 2, 3]);
        assert_eq!(order(&[1], &[1, 2], &[3]), [1, 3, 2]);
        assert_eq!(order(&[], &[2], &[3, 2]), [2, 3]);
        assert_eq!(order(&[4], &[4, 5], &[5, 6]), [4, 6]);
    }
}
