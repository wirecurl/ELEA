use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use elea_media::MediaKind;
use elea_protocol::{
    AssetKind, ErrorBody, FoundIn, FoundRow, FoundText, Paging, PictureSearch, ReadSoFar, SearchProgress, SearchQuery,
    SearchResults, TimelineAsset, TimelineScope,
};
use rusqlite::Connection;
use serde::Deserialize;
use time::Date;
use utoipa::IntoParams;
use uuid::Uuid;

use super::Window;
use super::commands::keyword_of;
use crate::auth::Auth;
use crate::db;
use crate::db::collections::Members;
use crate::db::labels::{Stars, Wanted};
use crate::db::sight::Libraries;
use crate::db::timeline::{Bounds, Filter};
use crate::error::Error;
use crate::extract::{Json, Query};
use crate::jobs::Job;
use crate::jobs::search::{refresh, repair};
use crate::ml::Failure;
use crate::search::Scope;
use crate::state::AppState;
use crate::text::{self, Line};

/// The longest search text, in characters.
pub(super) const MAX_TEXT: usize = 300;
/// How many of the closest assets are scored exactly.
const CANDIDATES: usize = 1000;
/// How many assets are found by their words, and as many by their camera, the newest ones.
const TEXTS: i64 = 1000;
/// How many rows of text say why an asset was found.
const ROWS: usize = 3;
/// The most people a search asks for at once.
const MAX_PEOPLE: usize = 10;
/// The most keywords.
const MAX_KEYWORDS: usize = 10;

#[utoipa::path(
    post,
    path = "/api/search",
    operation_id = "search",
    tag = "search",
    security(("session" = []), ("device" = [])),
    request_body = SearchQuery,
    responses(
        (status = OK, description = "The assets of the scope that have the words of the text or show what it describes and \
          pass the filters, the best match first; without a text all that pass them, the newest first. While what they show cannot be searched, those with the words", body = SearchResults),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_search_text`, `invalid_keyword` or `invalid_date_range`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "No words were found, and `search_disabled`, or `search_not_ready` while the model is \
          not in place",
          body = ErrorBody),
        (status = SERVICE_UNAVAILABLE, description = "No words were found, and `search_unavailable`: the model cannot run now", body = ErrorBody),
    )
)]
pub(super) async fn search(
    State(state): State<AppState>,
    auth: Auth,
    Json(query): Json<SearchQuery>,
) -> Result<axum::Json<SearchResults>, Error> {
    let text = query.text.trim();
    if text.chars().count() > MAX_TEXT || (text.is_empty() && !narrows(&query)) {
        return Err(Error::bad_request(
            "invalid_search_text",
            "the search text has up to 300 characters, and at least one without a filter",
        ));
    }
    let window = Window::of(Paging { offset: query.offset, limit: query.limit })?;
    let (filter, bounds) = narrowing(&query, auth.user)?;
    if text.is_empty() {
        let newest = move |conn: &Connection| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            Ok::<_, Error>(db::timeline::newest(conn, libraries, &filter, bounds, window.offset, window.limit)?)
        };
        let (total, assets) = state.store().read(newest).await?;
        return Ok(axum::Json(SearchResults { assets, total, texts: Vec::new(), pictures: PictureSearch::Searched }));
    }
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
            let photo = db::settings::text_recognition_enabled(conn)?;
            let saying = |expression: Option<String>| match expression {
                Some(expression) => db::timeline::saying(conn, libraries, &filter, bounds, expression, TEXTS),
                None => Ok(Vec::new()),
            };
            let words = words.as_ref();
            let whole = saying(words.map(|words| words.expression(photo, false)))?;
            let mut begun = saying(words.map(|words| words.expression(photo, true)))?;
            begun.extend(saying(words.and_then(|words| words.beside_camera(photo)))?);
            let taken = saying(words.map(text::Query::by_camera))?;
            let similar = match &vector {
                Ok(vector) => {
                    let scope = Scope {
                        libraries: libraries.ids(),
                        kind: bounds.kind,
                        favourites: filter.favourites,
                        archived: filter.archived,
                        place: filter.place,
                        placed: (bounds.from, bounds.before),
                        assets: db::timeline::candidates(conn, &filter)?,
                    };
                    let ids: Vec<Uuid> =
                        index.scan(vector, &scope, CANDIDATES).into_iter().map(|(asset, _)| asset).collect();
                    let assets = db::timeline::matching(conn, libraries, &filter, bounds, &ids)?;
                    rank(assets, &db::embeddings::vectors(conn, set.id, &ids)?, vector, set.threshold)
                }
                Err(_) => Vec::new(),
            };
            let said: HashSet<Uuid> = whole.iter().chain(&begun).chain(&taken).map(|asset| asset.id).collect();
            let found = arranged(whole, begun, similar, taken);
            let total = u32::try_from(found.len()).map_err(Error::internal)?;
            let offset = usize::try_from(window.offset).unwrap_or(usize::MAX);
            let assets: Vec<TimelineAsset> = found.into_iter().skip(offset).take(usize::from(window.limit)).collect();
            let ids: Vec<Uuid> = assets.iter().map(|asset| asset.id).filter(|id| said.contains(id)).collect();
            let texts = match words {
                Some(words) => found_texts(conn, words, photo, ids)?,
                None => Vec::new(),
            };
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

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct ProgressQuery {
    scope: TimelineScope,
}

#[utoipa::path(
    get,
    path = "/api/search/progress",
    operation_id = "show_search_progress",
    tag = "search",
    security(("session" = []), ("device" = [])),
    params(ProgressQuery),
    responses(
        (status = OK, description = "How far looking at the photos and videos of the scope is, while it goes on", body = SearchProgress),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn progress(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<ProgressQuery>,
) -> Result<axum::Json<SearchProgress>, Error> {
    let (pictures, texts) = (state.search().set().id, state.texts().set().id);
    let progress = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            // Counting takes a while in a large library, so nothing is counted while nothing is to be read.
            let goes_on = |jobs: [Job; 2]| db::jobs::any_open(conn, &[jobs[0].kind(), jobs[1].kind(), "derive"]);
            let unfinished = |so_far: ReadSoFar| (so_far.read < so_far.total).then_some(so_far);
            let pictures = if db::settings::smart_search_enabled(conn)? && goes_on([Job::DownloadModels, Job::Embed])? {
                unfinished(db::reading::pictures(conn, libraries, pictures)?)
            } else {
                None
            };
            let texts = if db::settings::text_recognition_enabled(conn)?
                && goes_on([Job::DownloadTextModels, Job::ReadTexts])?
            {
                unfinished(db::reading::texts(conn, libraries, texts)?)
            } else {
                None
            };
            Ok::<_, Error>(SearchProgress { pictures, texts })
        })
        .await?;
    Ok(axum::Json(progress))
}

/// What the filters of a search take in, once they are checked.
fn narrowing(query: &SearchQuery, user: Uuid) -> Result<(Filter, Bounds), Error> {
    if query.people.len() > MAX_PEOPLE {
        return Err(Error::invalid_request("people holds at most 10 ids"));
    }
    let people: HashSet<Uuid> = query.people.iter().copied().collect();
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
        collection: query.collection.map(|collection| Members::of(collection, user)),
        trip: None,
        labels: labels(query)?,
    };
    Ok((filter, bounds))
}

/// Whether a filter other than the libraries and the archive is set.
fn narrows(query: &SearchQuery) -> bool {
    query.kind.is_some()
        || query.favourites
        || query.place.is_some()
        || !query.people.is_empty()
        || query.from.is_some()
        || query.to.is_some()
        || query.collection.is_some()
        || query.rating.is_some()
        || query.unrated
        || !query.keywords.is_empty()
}

fn labels(query: &SearchQuery) -> Result<Wanted, Error> {
    let stars = match (query.rating, query.unrated) {
        (Some(_), true) => return Err(Error::invalid_request("rating and unrated exclude each other")),
        (Some(stars @ 1..=5), false) => Some(Stars::AtLeast(stars)),
        (Some(_), false) => return Err(Error::invalid_request("a rating is 1 to 5 stars")),
        (None, unrated) => unrated.then_some(Stars::None),
    };
    if query.keywords.len() > MAX_KEYWORDS {
        return Err(Error::invalid_request("keywords holds at most 10"));
    }
    let keywords = query.keywords.iter().map(|name| keyword_of(name).map(|keyword| keyword.key));
    let keywords: BTreeSet<String> = keywords.collect::<Result<_, _>>()?;
    Ok(Wanted { stars, keywords: keywords.into_iter().collect(), keywords_match: query.keywords_match })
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
/// only begin like it or are partly in the name of the camera. Without a whole word these are what somebody typing means,
/// so they come first. Those found by their camera alone are last, as it may have taken most of the library.
fn arranged(
    whole: Vec<TimelineAsset>,
    begun: Vec<TimelineAsset>,
    similar: Vec<TimelineAsset>,
    taken: Vec<TimelineAsset>,
) -> Vec<TimelineAsset> {
    let [first, second, third] = if whole.is_empty() { [begun, similar, whole] } else { [whole, similar, begun] };
    let (mut assets, mut stacks) = (HashSet::new(), HashSet::new());
    let mut found: Vec<TimelineAsset> = first.into_iter().chain(second).chain(third).chain(taken).collect();
    found.retain(|asset| assets.insert(asset.id) && asset.stack.as_ref().is_none_or(|stack| stacks.insert(stack.id)));
    found
}

/// By which rows of text each of `assets` was found, the text in the photos included if `photo`.
fn found_texts(
    conn: &Connection,
    words: &text::Query,
    photo: bool,
    assets: Vec<Uuid>,
) -> rusqlite::Result<Vec<FoundText>> {
    let mut lines = if photo { db::texts::lines(conn, &assets)? } else { HashMap::new() };
    let mut named = db::texts::named(conn, &assets)?;
    let of = |source: FoundIn, text: &str| text::excerpt(words, source, &Line::rows(text));
    let first = |source: FoundIn, names: &[String]| names.iter().flat_map(|name| of(source, name)).next();
    let found = |id: Uuid| {
        let named = named.remove(&id).unwrap_or_default();
        let mut rows: Vec<FoundRow> = named.caption.map(|caption| of(FoundIn::Caption, &caption)).unwrap_or_default();
        rows.extend(first(FoundIn::FileName, &named.files));
        rows.extend(lines.remove(&id).map(|lines| text::excerpt(words, FoundIn::Photo, &lines)).unwrap_or_default());
        rows.extend(first(FoundIn::Camera, &named.cameras));
        rows.truncate(ROWS);
        let keyword = named.keywords.iter().flat_map(|name| text::parts(words, &Line::rows(name))).next();
        let keyword = keyword.unwrap_or_default();
        (!rows.is_empty() || !keyword.is_empty()).then_some(FoundText { asset_id: id, rows, keyword })
    };
    Ok(assets.into_iter().filter_map(found).collect())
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
    use std::collections::HashMap;

    use axum::http::{Method, StatusCode};
    use jiff::Timestamp;
    use jiff::civil::{Date, DateTime};
    use serde::Deserialize;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::{MAX_TEXT, arranged, rank};
    use crate::api::timeline::tests::{DAY, MAY, add, set, stack};
    use crate::api::{command, move_to, shared_with};
    use crate::jobs::search::tests::indexed;
    use crate::jobs::texts::tests::{page, recognised};
    use crate::jobs::{Job, run_now};
    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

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

        let (selfies, videos) = (json!({ "collection": "selfies" }), json!({ "collection": "videos" }));
        assert_eq!(found(&app, &anna, "red", &selfies).await, NONE);
        app.sql("INSERT INTO asset_traits (trait, asset_id) SELECT 'selfie', id FROM assets", []).await;
        assert_eq!(found(&app, &anna, "red", &selfies).await, [red], "as the archive stays out");
        assert_eq!(found(&app, &anna, "red", &videos).await, NONE);
        let nobodys = json!({ "collection": "selfies", "people": [Uuid::now_v7()] });
        assert_eq!(found(&app, &anna, "red", &nobodys).await, NONE);
    }

    /// Searches for `text` with the filters in `more`, which the server refuses.
    async fn refusal(app: &TestApp, session: &Session, text: &str, more: &Value) -> (StatusCode, String) {
        let mut body = json!({ "text": text, "scope": "all" });
        body.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
        let response = search(app, session, &body).await;
        (response.status, response.error())
    }

    #[tokio::test]
    async fn stars_and_keywords_narrow_the_results_with_a_text_and_without() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let mut photos = Vec::new();
        for (day, colour) in ["red", "darkred", "crimson", "blue"].into_iter().enumerate() {
            let photo = indexed(&app, &anna, dir.path(), colour).await;
            let taken = 1_714_521_600 + i64::try_from(day).expect("small") * 86_400;
            app.sql(
                "UPDATE assets SET captured_local = ?1, captured_nanos = 0, capture_source = 'local' WHERE id = ?2",
                (taken, photo.to_string()),
            )
            .await;
            photos.push(photo);
        }
        let &[red, darkred, crimson, blue] = photos.as_slice() else { panic!("four photos") };
        for change in [
            json!({ "type": "setRating", "assetIds": [red], "rating": 3 }),
            json!({ "type": "setRating", "assetIds": [darkred, blue], "rating": 5 }),
            json!({ "type": "setRating", "assetIds": [crimson], "rating": 5 }),
            json!({ "type": "setRating", "assetIds": [crimson], "rating": null }),
            json!({ "type": "changeKeywords", "assetIds": [red, blue], "add": ["Käse", "See"], "remove": [] }),
            json!({ "type": "changeKeywords", "assetIds": [darkred], "add": ["See", "Zoo"], "remove": [] }),
            json!({ "type": "changeKeywords", "assetIds": [darkred], "add": [], "remove": ["Zoo"] }),
        ] {
            assert_eq!(command(&app, &anna, &change).await.status, StatusCode::OK, "{change}");
        }

        for (filters, expected) in [
            (json!({ "rating": 1 }), vec![blue, darkred, red]),
            (json!({ "rating": 4 }), vec![blue, darkred]),
            (json!({ "unrated": true }), vec![crimson]),
            (json!({ "keywords": ["see"] }), vec![blue, darkred, red]),
            (json!({ "keywords": ["see", "KA\u{308}SE"] }), vec![blue, red]),
            (json!({ "keywords": ["see", "SEE"] }), vec![blue, darkred, red]),
            (json!({ "keywords": ["see", "zoo"] }), vec![]),
            (json!({ "keywords": ["zoo", "käse"], "keywordsMatch": "any" }), vec![blue, red]),
            (json!({ "keywords": ["käse"], "rating": 5 }), vec![blue]),
            (json!({ "keywords": ["käse"], "unrated": true }), vec![]),
            (json!({ "rating": 5, "to": "2024-05-02" }), vec![darkred]),
            (json!({ "from": "2024-05-03" }), vec![blue, crimson]),
        ] {
            assert_eq!(found(&app, &anna, " ", &filters).await, expected, "{filters}: the newest first");
            let mut of_red: Vec<Uuid> = expected.into_iter().filter(|photo| *photo != blue).collect();
            let mut found = found(&app, &anna, "red", &filters).await;
            of_red.sort();
            found.sort();
            assert_eq!(found, of_red, "{filters}: of what the text finds");
        }
        let page = json!({ "text": "", "scope": "all", "rating": 1, "offset": 1, "limit": 1 });
        let page = search(&app, &anna, &page).await.json();
        assert_eq!((&page["total"], &page["pictures"]), (&json!(3), &json!("searched")));
        assert_eq!((page["assets"].as_array().map(Vec::len), &page["assets"][0]["id"]), (Some(1), &json!(darkred)));
        let behind = json!({ "text": "", "scope": "all", "rating": 1, "offset": 3 });
        let behind = search(&app, &anna, &behind).await.json();
        assert_eq!((&behind["total"], &behind["assets"]), (&json!(3), &json!([])), "behind the last page");

        let many: Vec<String> = (0..11).map(|number| format!("k{number}")).collect();
        for (filters, error) in [
            (json!({ "rating": 0 }), "invalid_request"),
            (json!({ "rating": 6 }), "invalid_request"),
            (json!({ "rating": 2, "unrated": true }), "invalid_request"),
            (json!({ "keywords": [" "] }), "invalid_keyword"),
            (json!({ "keywords": many }), "invalid_request"),
        ] {
            let refused = refusal(&app, &anna, "red", &filters).await;
            assert_eq!(refused, (StatusCode::BAD_REQUEST, error.to_owned()), "{filters}");
        }
        for filters in [json!({}), json!({ "archived": true }), json!({ "scope": "personal" })] {
            let refused = refusal(&app, &anna, "", &filters).await;
            assert_eq!(refused, (StatusCode::BAD_REQUEST, "invalid_search_text".to_owned()), "{filters}");
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cases {
        assets: Vec<CaseAsset>,
        stacks: Vec<CaseStack>,
        shown: Vec<Shown>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CaseAsset {
        name: String,
        taken: String,
        file: u32,
        library: Option<String>,
        by: Option<String>,
        rating: Option<u8>,
        #[serde(default)]
        keywords: Vec<String>,
        #[serde(default)]
        archived: bool,
        #[serde(default)]
        trashed: bool,
        stack: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CaseStack {
        name: String,
        key: String,
    }

    #[derive(Deserialize)]
    struct Shown {
        assets: Vec<String>,
        #[serde(flatten)]
        filters: Value,
    }

    #[tokio::test]
    async fn shows_what_the_cases_for_clients_say() {
        let cases: Cases = serde_json::from_str(include_str!("../../../protocol/label-cases.json")).expect("cases");
        let app = TestApp::new();
        let users =
            HashMap::from([("anna", app.sign_up("anna", false).await), ("ben", app.sign_up("ben", false).await)]);
        shared_with(&app, &users["anna"], &[&users["ben"]]).await;
        let mut ids = HashMap::new();
        let mut stacks: HashMap<String, Vec<Uuid>> = HashMap::new();
        for asset in cases.assets {
            let by = &users[asset.by.as_deref().unwrap_or("anna")];
            let taken: Date = asset.taken.parse().expect("a date");
            let noon = taken.duration_since(Date::constant(1970, 1, 1)).as_secs() + DAY / 2;
            let id = add(&app, by, asset.library.as_deref().unwrap_or("personal"), asset.file, Some(noon)).await;
            for change in [
                json!({ "type": "setRating", "assetIds": [id], "rating": asset.rating }),
                json!({ "type": "changeKeywords", "assetIds": [id], "add": asset.keywords, "remove": ["nobody has it"] }),
            ] {
                assert_eq!(command(&app, by, &change).await.status, StatusCode::OK, "{change}");
            }
            app.sql(
                "UPDATE assets SET archived = ?2, trashed_at = CASE WHEN ?3 THEN 1 END, \
                   trashed_by = CASE WHEN ?3 THEN contributor_id END WHERE id = ?1",
                (id.to_string(), asset.archived, asset.trashed),
            )
            .await;
            if let Some(name) = asset.stack {
                stacks.entry(name).or_default().push(id);
            }
            assert!(ids.insert(asset.name, id).is_none(), "each has a name of its own");
        }
        for CaseStack { name, key } in cases.stacks {
            stack(&app, &stacks[&name], ids[&key]).await;
        }

        for Shown { assets, filters } in cases.shown {
            let expected: Vec<Uuid> = assets.iter().map(|name| ids[name]).collect();
            assert_eq!(found(&app, &users["anna"], "", &filters).await, expected, "{filters}");
        }
    }

    /// See `SearchFilters` in `crates/library`.
    #[derive(Deserialize)]
    struct SearchCases {
        people: Vec<CasePerson>,
        assets: Vec<SearchedAsset>,
        stacks: Vec<CaseStack>,
        shown: Vec<Shown>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CasePerson {
        name: String,
        library: String,
    }

    #[derive(Deserialize)]
    #[serde(default, deny_unknown_fields)]
    #[expect(clippy::struct_excessive_bools, reason = "independent facts of the photo")]
    struct SearchedAsset {
        name: String,
        taken: Option<String>,
        offset: Option<i32>,
        arrived: Option<String>,
        file: u32,
        library: String,
        by: String,
        kind: String,
        place: Option<String>,
        people: Vec<String>,
        favourite: bool,
        archived: bool,
        trashed: bool,
        hidden: bool,
        stack: Option<String>,
    }

    impl Default for SearchedAsset {
        fn default() -> Self {
            Self {
                name: String::new(),
                taken: None,
                offset: None,
                arrived: None,
                file: 0,
                library: "personal".to_owned(),
                by: "anna".to_owned(),
                kind: "image".to_owned(),
                place: None,
                people: Vec::new(),
                favourite: false,
                archived: false,
                trashed: false,
                hidden: false,
                stack: None,
            }
        }
    }

    const PLACES: [(u32, &str); 3] = [(1, "Basel"), (2, "Lisbon"), (3, "Chur")];

    fn place_id(name: &str) -> u32 {
        PLACES.into_iter().find_map(|(id, city)| (city == name).then_some(id)).expect("a place")
    }

    async fn add_case(app: &TestApp, by: &Session, asset: &SearchedAsset, people: &HashMap<String, Uuid>) -> Uuid {
        let taken = asset.taken.as_deref().map(|taken| {
            let taken: DateTime = taken.parse().expect("a time");
            taken.duration_since(DateTime::constant(1970, 1, 1, 0, 0, 0, 0)).as_secs()
        });
        let arrived = asset.arrived.as_deref().map(|arrived| {
            let arrived: Timestamp = arrived.parse().expect("a time");
            arrived.as_second()
        });
        let id = add(app, by, &asset.library, asset.file, taken).await;
        app.sql(
            "UPDATE assets SET kind = ?2, captured_offset = ?3, place_id = ?4, place_checked = 1, favourite = ?5, \
               archived = ?6, trashed_at = CASE WHEN ?7 THEN 1 END, trashed_by = CASE WHEN ?7 THEN contributor_id END, \
               created_at = coalesce(?8, created_at), \
               capture_source = CASE WHEN ?3 IS NULL AND captured_local IS NOT NULL THEN 'local' ELSE capture_source END \
             WHERE id = ?1",
            (
                id.to_string(),
                asset.kind.clone(),
                asset.offset,
                asset.place.as_deref().map(place_id),
                asset.favourite,
                asset.archived,
                asset.trashed,
                arrived,
            ),
        )
        .await;
        if asset.hidden {
            app.sql(
                "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) VALUES (?1, ?2, ?2, 0, 1)",
                [by.id.clone(), id.to_string()],
            )
            .await;
        }
        for name in &asset.people {
            app.sql(
                "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, \
                   model, person_id, created_at, seq) \
                 SELECT ?1, id, library_id, 0, 0, 1, 1, 1, 1, 1, 'm', ?2, 0, 1 FROM assets WHERE id = ?3",
                [Uuid::now_v7().to_string(), people[name].to_string(), id.to_string()],
            )
            .await;
        }
        id
    }

    #[tokio::test]
    async fn leaves_what_the_filters_of_the_clients_do() {
        let cases: SearchCases =
            serde_json::from_str(include_str!("../../../protocol/search-cases.json")).expect("cases");
        let app = TestApp::new();
        let mut users = HashMap::new();
        for name in ["anna", "ben", "carl"] {
            users.insert(name, app.sign_up(name, false).await);
        }
        shared_with(&app, &users["anna"], &[&users["ben"]]).await;
        for (id, city) in PLACES {
            app.sql(
                "INSERT INTO places (id, city, country, latitude, longitude) VALUES (?1, ?2, 'XX', 1, 2)",
                (id, city),
            )
            .await;
        }
        let mut people = HashMap::new();
        for CasePerson { name, library } in cases.people {
            let id = Uuid::now_v7();
            app.sql(
                "INSERT INTO people (id, library_id, name, created_at, seq) SELECT ?1, l.id, ?2, 0, 1 FROM libraries l \
                 WHERE l.kind = ?3 AND (l.owner_id = ?4 OR ?3 = 'shared')",
                [id.to_string(), name.clone(), library, users["anna"].id.clone()],
            )
            .await;
            people.insert(name, id);
        }
        let mut ids = HashMap::new();
        let mut stacks: HashMap<String, Vec<Uuid>> = HashMap::new();
        for asset in cases.assets {
            let id = add_case(&app, &users[asset.by.as_str()], &asset, &people).await;
            if let Some(name) = asset.stack {
                stacks.entry(name).or_default().push(id);
            }
            assert!(ids.insert(asset.name, id).is_none(), "each has a name of its own");
        }
        for CaseStack { name, key } in cases.stacks {
            stack(&app, &stacks[&name], ids[&key]).await;
        }

        for Shown { assets, mut filters } in cases.shown {
            let expected: Vec<Uuid> = assets.iter().map(|name| ids[name]).collect();
            if let Some(place) = filters.get_mut("place") {
                *place = json!(place_id(place.as_str().expect("a name")));
            }
            for person in filters.get_mut("people").and_then(Value::as_array_mut).into_iter().flatten() {
                *person = json!(people[person.as_str().expect("a name")]);
            }
            assert_eq!(found(&app, &users["anna"], "", &filters).await, expected, "{filters}");
        }
    }

    #[tokio::test]
    async fn without_a_text_it_shows_what_the_timeline_does_and_needs_no_model() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let [key, member, own, trashed, archived, hidden] =
            [1, 2, 3, 4, 5, 6].map(|blob| (blob, MAY + i64::from(blob)));
        let key = add(&app, &anna, "personal", key.0, Some(key.1)).await;
        let member = add(&app, &anna, "personal", member.0, Some(member.1)).await;
        stack(&app, &[key, member], key).await;
        let own = add(&app, &anna, "personal", own.0, Some(own.1)).await;
        let shared = add(&app, &ben, "shared", 3, Some(MAY + 3)).await;
        let trashed = add(&app, &anna, "personal", trashed.0, Some(trashed.1)).await;
        let archived = add(&app, &anna, "personal", archived.0, Some(archived.1)).await;
        let hidden = add(&app, &anna, "shared", hidden.0, Some(hidden.1)).await;
        let bens = add(&app, &ben, "personal", 7, Some(MAY + 7)).await;
        for asset in [key, member, own, shared, trashed, archived, hidden, bens] {
            set(&app, "INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES (?1, 4, 1)", asset).await;
        }
        set(&app, "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", trashed).await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", archived).await;
        app.sql(
            "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) VALUES (?1, ?2, 'c', 0, 1)",
            [anna.id.clone(), hidden.to_string()],
        )
        .await;
        let rated = |more: Value| {
            let mut filters = json!({ "rating": 4 });
            filters.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
            filters
        };

        assert_eq!(found(&app, &anna, "", &rated(json!({}))).await, [shared, key], "a copy and a stack once");
        assert_eq!(found(&app, &anna, "", &rated(json!({ "scope": "personal" }))).await, [own, key]);
        assert_eq!(found(&app, &anna, "", &rated(json!({ "archived": true }))).await, [archived]);
        assert_eq!(found(&app, &ben, "", &rated(json!({}))).await, [bens, hidden, shared]);
        set(&app, "DELETE FROM asset_ratings WHERE asset_id = ?1", key).await;
        assert_eq!(found(&app, &anna, "", &rated(json!({}))).await, [shared, member], "what fits of the stack");
        assert_eq!(found(&app, &anna, "", &json!({ "unrated": true })).await, [key]);
        set(&app, "DELETE FROM asset_ratings WHERE asset_id = ?1", shared).await;
        assert_eq!(found(&app, &anna, "", &rated(json!({}))).await, [own, member], "the copy that has the stars");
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

    async fn progress(app: &TestApp, session: &Session, scope: &str) -> Value {
        let uri = format!("/api/search/progress?scope={scope}");
        let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    #[tokio::test]
    async fn says_how_far_looking_at_the_photos_is_until_all_are() {
        let app = TestApp::new();
        app.install_models();
        app.install_text_models();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        assert_eq!(progress(&app, &anna, "all").await, json!({}), "nothing to read");
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        page(&app, &anna, dir.path(), &["EAR"]).await;
        let shared = page(&app, &ben, dir.path(), &["TONNE"]).await;
        assert_eq!(move_to(&app, &ben, &[shared], "shared").await.status, StatusCode::NO_CONTENT);
        page(&app, &ben, dir.path(), &["LAR"]).await;
        recognised(&app).await;
        // Both wait: its thumbnail is not made yet.
        let coming = app.upload(&anna, "photo", &fixtures::colour(dir.path(), "red.jpg", "red")).await;
        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, run_after, created_at, updated_at) \
             VALUES ('a', 'embed', '{}', 0, 'running', 0, 0, 0)",
            [],
        )
        .await;

        let of = |read: u64, total: u64| json!({ "read": read, "total": total });
        assert_eq!(progress(&app, &anna, "all").await, json!({ "pictures": of(0, 3), "texts": of(2, 3) }));
        assert_eq!(progress(&app, &anna, "shared").await, json!({ "pictures": of(0, 1) }));
        assert_eq!(progress(&app, &ben, "personal").await, json!({ "pictures": of(0, 1) }), "only their own");

        app.sql("UPDATE settings SET smart_search_enabled = 0", []).await;
        assert_eq!(progress(&app, &anna, "all").await, json!({ "texts": of(2, 3) }));

        // What cannot be shown is not waited for.
        app.sql("UPDATE jobs SET state = 'failed' WHERE payload LIKE '%' || ?1 || '%'", [coming.to_string()]).await;
        app.sql("UPDATE settings SET smart_search_enabled = 1", []).await;
        assert_eq!(progress(&app, &anna, "all").await, json!({ "pictures": of(0, 2) }));
        run_now(app.state(), Job::Embed).await.expect("embedded");
        assert_eq!(progress(&app, &anna, "all").await, json!({}));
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

    /// Gives the one file of an asset a name and a camera.
    async fn named(app: &TestApp, asset: Uuid, name: &str, make: Option<&'static str>, model: &str) {
        app.sql(
            "UPDATE resources SET original_filename = ?2, camera_make = ?3, camera_model = ?4 WHERE asset_id = ?1",
            (asset.to_string(), name.to_owned(), make, model.to_owned()),
        )
        .await;
    }

    /// The index holds what its table does, and the table what the assets say.
    async fn index_is_sound(app: &TestApp) {
        app.sql("INSERT INTO search_index (search_index, rank) VALUES ('integrity-check', 1)", []).await;
        let outdated = "SELECT count(*) FROM assets a LEFT JOIN asset_words w ON w.asset_id = a.id \
             LEFT JOIN file_words f ON f.asset_id = a.id LEFT JOIN photo_texts t ON t.asset_id = a.id \
             WHERE w.id IS NULL OR (w.words, w.joined, w.caption, w.names, w.camera) \
               IS NOT (t.words, t.joined, words_of(a.caption), f.names, f.camera)";
        assert_eq!(app.query_i64(outdated, []).await, 0);
        let rows = "SELECT (SELECT count(*) FROM asset_words) - (SELECT count(*) FROM assets)";
        assert_eq!(app.query_i64(rows, []).await, 0);
    }

    #[tokio::test]
    async fn photos_are_found_by_name_caption_and_camera_without_any_model() {
        let app = TestApp::new();
        app.sql("UPDATE settings SET smart_search_enabled = 0, text_recognition_enabled = 0", []).await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let mut photos = Vec::new();
        for (shade, name, make, model) in [
            (0, "IMG_1234.HEIC", Some("Apple"), "iPhone 15 Pro"),
            (90, "IMG_1235.JPG", Some("FUJIFILM"), "X-T5"),
            (180, "Größe.jpg", Some("Canon"), "Canon EOS R5"),
        ] {
            let file = crate::testing::fixtures::picture(dir.path(), &format!("{shade}.jpg"), shade);
            let photo = app.upload(&anna, "photo", &file).await;
            named(&app, photo, name, make, model).await;
            photos.push(photo);
        }
        let [phone, fuji, canon] = photos[..] else { panic!("three photos") };
        let caption = json!({ "type": "setCaption", "assetId": canon, "caption": "Omas Geburtstag\nin Lörrach 1234" });
        command(&app, &anna, &caption).await;
        index_is_sound(&app).await;

        for (text, expected) in [
            ("IMG_1234", vec![phone]),
            ("img1234.heic", vec![phone]),
            ("IMG_12", vec![fuji, phone]),
            ("groesse", vec![canon]),
            ("X-T5", vec![fuji]),
            ("xt5", vec![fuji]),
            ("canon r5", vec![canon]),
            ("geburtstag Loerrach", vec![canon]),
            ("1234", vec![canon, phone]),
            ("iphone 1234", vec![phone]),
            ("xt5 1235", vec![fuji]),
        ] {
            assert_eq!(found(&app, &anna, text, &json!({})).await, expected, "{text}");
        }
        let nothing = search(&app, &anna, &json!({ "text": "Nikon", "scope": "all" })).await;
        assert_eq!((nothing.status, nothing.error()), (StatusCode::CONFLICT, "search_disabled".to_owned()));

        let why = async |text: &str| {
            let results = search(&app, &anna, &json!({ "text": text, "scope": "all" })).await.json();
            let sources = results["texts"][0]["rows"].as_array().expect("rows").iter().map(|row| row["source"].clone());
            sources.zip(rows(&results, 0)).collect::<Vec<_>>()
        };
        assert_eq!(why("img_1234").await, [(json!("fileName"), "[IMG_1234.HEIC]".to_owned())]);
        assert_eq!(why("x-t5").await, [(json!("camera"), "FUJIFILM [X-T5]".to_owned())]);
        assert_eq!(
            why("canon lörrach").await,
            [(json!("caption"), "in [Lörrach] 1234".to_owned()), (json!("camera"), "[Canon] EOS R5".to_owned())]
        );

        command(&app, &anna, &json!({ "type": "setCaption", "assetId": canon, "caption": "" })).await;
        named(&app, phone, "Renamed.heic", None, "Pixel 9").await;
        index_is_sound(&app).await;
        for text in ["geburtstag", "IMG_1234", "iphone"] {
            assert_eq!(
                search(&app, &anna, &json!({ "text": text, "scope": "all" })).await.status,
                StatusCode::CONFLICT
            );
        }
        for kind in ["trash", "deletePermanently"] {
            command(&app, &anna, &json!({ "type": kind, "assetIds": [fuji] })).await;
            assert_eq!(
                search(&app, &anna, &json!({ "text": "X-T5", "scope": "all" })).await.status,
                StatusCode::CONFLICT
            );
        }
        index_is_sound(&app).await;
    }

    #[tokio::test]
    async fn a_camera_comes_after_what_looks_similar_and_names_stay_in_their_library() {
        let app = TestApp::new();
        app.install_models();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = indexed(&app, &anna, dir.path(), "red").await;
        let blue = indexed(&app, &anna, dir.path(), "blue").await;
        let green = indexed(&app, &anna, dir.path(), "green").await;
        named(&app, blue, "sky.jpg", Some("RED"), "Komodo").await;
        named(&app, green, "red wine.jpg", None, "Pixel").await;

        assert_eq!(found(&app, &anna, "red", &json!({})).await, [green, red, blue]);
        assert_eq!(found(&app, &anna, "red sky", &json!({})).await.first(), Some(&blue));
        assert_eq!(search(&app, &ben, &json!({ "text": "wine", "scope": "all" })).await.json()["texts"], json!([]));
        assert_eq!(found(&app, &ben, "komodo", &json!({})).await, NONE);
        move_to(&app, &anna, &[blue], "shared").await;
        assert_eq!(found(&app, &ben, "komodo", &json!({})).await, [blue]);
        index_is_sound(&app).await;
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
        let order = |whole: &[u128], begun: &[u128], similar: &[u128], taken: &[u128]| -> Vec<u128> {
            // Four and five are in a stack.
            let assets = |ids: &[u128]| ids.iter().map(|&id| asset(id, id == 4 || id == 5)).collect();
            let found = arranged(assets(whole), assets(begun), assets(similar), assets(taken));
            found.iter().map(|asset| asset.id.as_u128()).collect()
        };
        assert_eq!(order(&[1], &[1, 2], &[2, 3, 1], &[]), [1, 2, 3]);
        assert_eq!(order(&[1], &[1, 2], &[3], &[7, 1]), [1, 3, 2, 7]);
        assert_eq!(order(&[], &[2], &[3, 2], &[]), [2, 3]);
        assert_eq!(order(&[4], &[4, 5], &[5, 6], &[5]), [4, 6]);
    }
}
