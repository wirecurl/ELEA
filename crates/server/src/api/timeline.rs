use std::num::NonZeroU32;

use axum::extract::State;
use elea_protocol::{
    Collection, ErrorBody, StackAssets, TimelineAsset, TimelineBucket, TimelineOrder, TimelinePosition, TimelineScope,
    TimelineView,
};
use serde::Deserialize;
use time::Month;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Auth;
use crate::db;
use crate::db::collections::Members;
use crate::db::sight::Libraries;
use crate::db::timeline::{Filter, Part};
use crate::db::trips::Span;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct BucketsQuery {
    scope: TimelineScope,
    /// `library` when left out.
    #[serde(default)]
    #[param(required = false)]
    view: TimelineView,
    /// Only the assets taken at the place with this id.
    #[serde(default)]
    place: Option<u32>,
    /// Only the assets that show the person with this id.
    #[serde(default)]
    person: Option<Uuid>,
    /// Only the assets of this collection.
    #[serde(default)]
    collection: Option<Collection>,
    /// Only the assets of the user's trip with this id.
    #[serde(default)]
    trip: Option<Uuid>,
    /// `captured` when left out.
    #[serde(default)]
    #[param(required = false)]
    order: TimelineOrder,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct StackQuery {
    scope: TimelineScope,
    /// `library` when left out.
    #[serde(default)]
    #[param(required = false)]
    view: TimelineView,
    /// Only the assets taken at the place with this id.
    #[serde(default)]
    place: Option<u32>,
    /// Only the assets that show the person with this id.
    #[serde(default)]
    person: Option<Uuid>,
    /// Only the assets of this collection.
    #[serde(default)]
    collection: Option<Collection>,
    /// Only the assets of the user's trip with this id.
    #[serde(default)]
    trip: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct MonthQuery {
    scope: TimelineScope,
    /// `library` when left out.
    #[serde(default)]
    #[param(required = false)]
    view: TimelineView,
    /// Only the assets taken at the place with this id.
    #[serde(default)]
    place: Option<u32>,
    /// Only the assets that show the person with this id.
    #[serde(default)]
    person: Option<Uuid>,
    /// Only the assets of this collection.
    #[serde(default)]
    collection: Option<Collection>,
    /// Only the assets of the user's trip with this id.
    #[serde(default)]
    trip: Option<Uuid>,
    /// `captured` when left out.
    #[serde(default)]
    #[param(required = false)]
    order: TimelineOrder,
    /// `YYYY-MM`.
    month: String,
    /// How many of the month's assets to skip, for a client that reads a large month in parts.
    #[serde(default)]
    #[param(required = false)]
    offset: u32,
    /// The most assets to list, at least 1; all when left out.
    #[param(value_type = Option<u32>, minimum = 1)]
    limit: Option<NonZeroU32>,
}

#[utoipa::path(
    get,
    operation_id = "timeline_buckets",
    path = "/api/timeline/buckets",
    tag = "timeline",
    security(("session" = []), ("device" = [])),
    params(BucketsQuery),
    responses(
        (status = OK, description = "The months with assets in the scope and view, newest first", body = [TimelineBucket]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn buckets(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<BucketsQuery>,
) -> Result<axum::Json<Vec<TimelineBucket>>, Error> {
    let buckets = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            let collection = query.collection.map(|collection| Members::of(collection, auth.user));
            let trip = query.trip.map(|trip| Span::of(conn, auth.user, trip)).transpose()?;
            let filter = Filter { trip, ..Filter::view(query.view, query.place, query.person, collection) };
            Ok::<_, Error>(db::timeline::buckets(conn, libraries, &filter, query.order)?)
        })
        .await?;
    Ok(axum::Json(buckets))
}

#[utoipa::path(
    get,
    operation_id = "timeline_month",
    path = "/api/timeline",
    tag = "timeline",
    security(("session" = []), ("device" = [])),
    params(MonthQuery),
    responses(
        (status = OK, description = "The assets of the month in the scope and view, or the part asked for, newest first", body = [TimelineAsset]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn month(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<MonthQuery>,
) -> Result<axum::Json<Vec<TimelineAsset>>, Error> {
    let month = parse_month(&query.month).ok_or_else(|| Error::invalid_request("month is YYYY-MM"))?;
    let part = Part { offset: query.offset, limit: query.limit.map(NonZeroU32::get) };
    let assets = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            let collection = query.collection.map(|collection| Members::of(collection, auth.user));
            let trip = query.trip.map(|trip| Span::of(conn, auth.user, trip)).transpose()?;
            let filter = Filter { trip, ..Filter::view(query.view, query.place, query.person, collection) };
            Ok::<_, Error>(db::timeline::month(conn, libraries, &filter, query.order, month, part)?)
        })
        .await?;
    Ok(axum::Json(assets))
}

#[utoipa::path(
    get,
    operation_id = "timeline_position",
    path = "/api/timeline/positions/{id}",
    tag = "timeline",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset"), BucketsQuery),
    responses(
        (status = OK, description = "Where the timeline shows the asset, or the one its stack is shown as", body = TimelinePosition),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found` when the scope and view show neither", body = ErrorBody),
    )
)]
pub(super) async fn position(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(query): Query<BucketsQuery>,
) -> Result<axum::Json<TimelinePosition>, Error> {
    let position = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            let collection = query.collection.map(|collection| Members::of(collection, auth.user));
            let trip = query.trip.map(|trip| Span::of(conn, auth.user, trip)).transpose()?;
            let filter = Filter { trip, ..Filter::view(query.view, query.place, query.person, collection) };
            Ok::<_, Error>(db::timeline::position(conn, libraries, &filter, query.order, id)?)
        })
        .await?;
    position.map(axum::Json).ok_or_else(|| Error::not_found("asset_not_found"))
}

#[utoipa::path(
    get,
    operation_id = "timeline_stack",
    path = "/api/timeline/stacks/{id}",
    tag = "timeline",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The stack"), StackQuery),
    responses(
        (status = OK, description = "The stack's assets the timeline shows in the scope and view, earliest first", body = StackAssets),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`stack_not_found` when the scope and view show none of its assets", body = ErrorBody),
    )
)]
pub(super) async fn stack(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(query): Query<StackQuery>,
) -> Result<axum::Json<StackAssets>, Error> {
    let stack = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            let collection = query.collection.map(|collection| Members::of(collection, auth.user));
            let trip = query.trip.map(|trip| Span::of(conn, auth.user, trip)).transpose()?;
            let filter = Filter { trip, ..Filter::view(query.view, query.place, query.person, collection) };
            Ok::<_, Error>(db::timeline::stack(conn, libraries, &filter, id)?)
        })
        .await?;
    stack.map(axum::Json).ok_or_else(|| Error::not_found("stack_not_found"))
}

/// A month as `YYYY-MM` with exactly four and two digits.
fn parse_month(text: &str) -> Option<(i32, Month)> {
    let (year, month) = text.split_once('-')?;
    let digits = |part: &str, len: usize| part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(year, 4) || !digits(month, 2) {
        return None;
    }
    Some((year.parse().ok()?, Month::try_from(month.parse::<u8>().ok()?).ok()?))
}

#[cfg(test)]
pub(super) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::libraries::tests::{create_shared, shared_with};
    use crate::testing::{Session, TestApp, request};

    /// 2024-05-15 12:00 local time.
    pub(crate) const MAY: i64 = 1_715_774_400;
    pub(crate) const DAY: i64 = 86_400;

    /// A visible image in `library` (`personal` or `shared`) contributed by `session`, whose primary file is blob
    /// number `blob`, taken at local time `captured` with offset +02:00.
    pub(crate) async fn add(app: &TestApp, session: &Session, library: &str, blob: u32, captured: Option<i64>) -> Uuid {
        let (asset, resource, sha) = (Uuid::now_v7(), Uuid::now_v7(), format!("{blob:064x}"));
        app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 3, 0) ON CONFLICT DO NOTHING", [sha.clone()])
            .await;
        app.sql(
            "INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, \
               captured_offset, capture_source, camera_photo, created_at, seq) \
             SELECT ?1, l.id, ?2, 'image', ?4, CASE WHEN ?4 IS NOT NULL THEN 0 END, \
               CASE WHEN ?4 IS NOT NULL THEN 7200 END, CASE WHEN ?4 IS NOT NULL THEN 'offset' END, 1, ?5, 1 \
             FROM libraries l WHERE (?3 = 'shared' AND l.kind = 'shared') OR (?3 = 'personal' AND l.owner_id = ?2)",
            (asset.to_string(), session.id.clone(), library.to_owned(), captured, MAY + 40 * DAY),
        )
        .await;
        add_resource(app, asset, resource, &sha, "photo", false).await;
        app.sql("UPDATE assets SET primary_resource_id = ?1 WHERE id = ?2", [resource.to_string(), asset.to_string()])
            .await;
        asset
    }

    pub(crate) async fn add_resource(app: &TestApp, asset: Uuid, resource: Uuid, sha: &str, role: &str, raw: bool) {
        app.sql(
            "INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 3, 0) ON CONFLICT DO NOTHING",
            [sha.to_owned()],
        )
        .await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, camera_raw, \
               created_at) VALUES (?1, ?2, ?3, ?4, '{}', 1, 'image', ?5, 0)",
            (resource.to_string(), asset.to_string(), sha.to_owned(), role.to_owned(), raw),
        )
        .await;
    }

    pub(crate) async fn set(app: &TestApp, sql: &'static str, asset: Uuid) {
        app.sql(sql, [asset.to_string()]).await;
    }

    /// Puts the assets into one burst stack of their library with `key` as its key photo.
    pub(crate) async fn stack(app: &TestApp, members: &[Uuid], key: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        app.sql(
            "INSERT INTO stacks (id, library_id, kind, burst_id, key_asset_id, created_at, seq) \
             SELECT ?1, library_id, 'burst', 'b', id, 0, 1 FROM assets WHERE id = ?2",
            [id.to_string(), key.to_string()],
        )
        .await;
        for member in members {
            app.sql("UPDATE assets SET stack_id = ?1 WHERE id = ?2", [id.to_string(), member.to_string()]).await;
        }
        id
    }

    pub(crate) async fn get(app: &TestApp, session: &Session, uri: &str) -> Value {
        let response = app.send(request(Method::GET, uri).session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    async fn ids(app: &TestApp, session: &Session, scope: &str, month: &str) -> Vec<Uuid> {
        ids_in(app, session, &format!("/api/timeline?scope={scope}&month={month}")).await
    }

    pub(crate) async fn ids_in(app: &TestApp, session: &Session, uri: &str) -> Vec<Uuid> {
        ids_of(&get(app, session, uri).await)
    }

    pub(crate) fn ids_of(assets: &Value) -> Vec<Uuid> {
        assets
            .as_array()
            .expect("a list")
            .iter()
            .map(|asset| asset["id"].as_str().and_then(|id| id.parse().ok()).expect("an id"))
            .collect()
    }

    #[tokio::test]
    async fn months_count_by_local_capture_date_newest_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        // 2024-05-31 23:30 and 2024-06-01 00:30 local; the second is still May in UTC.
        add(&app, &anna, "personal", 1, Some(MAY + 16 * DAY + 41_400)).await;
        add(&app, &anna, "personal", 2, Some(MAY + 17 * DAY - 41_400)).await;
        add(&app, &anna, "personal", 3, Some(MAY)).await;
        add(&app, &anna, "personal", 4, Some(-DAY)).await;
        // Without a capture time an asset is placed by its arrival, 2024-06-24.
        add(&app, &anna, "personal", 5, None).await;
        add(&app, &ben, "personal", 6, Some(MAY)).await;

        let buckets = get(&app, &anna, "/api/timeline/buckets?scope=all").await;

        assert_eq!(
            buckets,
            json!([
                { "month": "2024-06", "count": 2, "aspects": "gg", "places": [], "morePlaces": 0 },
                { "month": "2024-05", "count": 2, "aspects": "gg", "places": [], "morePlaces": 0 },
                { "month": "1969-12", "count": 1, "aspects": "g", "places": [], "morePlaces": 0 },
            ])
        );
    }

    /// Has an asset arrive at `time` in UTC, such as `2024-05-31 23:30:00`.
    async fn arrived(app: &TestApp, asset: Uuid, time: &'static str) {
        app.sql("UPDATE assets SET created_at = unixepoch(?1) WHERE id = ?2", (time, asset.to_string())).await;
    }

    #[tokio::test]
    async fn goes_by_when_assets_were_added_instead() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let old = add(&app, &anna, "personal", 1, Some(-DAY)).await;
        let new = add(&app, &anna, "personal", 2, Some(MAY)).await;
        let undated = add(&app, &anna, "personal", 3, None).await;
        let together = add(&app, &anna, "personal", 4, Some(MAY + DAY)).await;
        let bens = add(&app, &ben, "personal", 5, Some(MAY)).await;
        for (asset, time) in [
            (new, "2024-05-31 23:59:59"),
            (old, "2024-06-01 00:00:00"),
            (undated, "2024-06-30 23:59:59"),
            (together, "2024-06-30 23:59:59"),
            (bens, "2024-06-02 00:00:00"),
        ] {
            arrived(&app, asset, time).await;
        }

        let buckets = get(&app, &anna, "/api/timeline/buckets?scope=all&order=added").await;
        assert_eq!(
            buckets,
            json!([
                { "month": "2024-06", "count": 3, "aspects": "ggg", "places": [], "morePlaces": 0 },
                { "month": "2024-05", "count": 1, "aspects": "g", "places": [], "morePlaces": 0 },
            ])
        );
        let month = |month: &str| format!("/api/timeline?scope=all&order=added&month={month}");
        assert_eq!(ids_in(&app, &anna, &month("2024-06")).await, [together, undated, old]);
        assert_eq!(ids_in(&app, &anna, &month("2024-05")).await, [new]);
        assert_eq!(get(&app, &anna, &month("1969-12")).await, json!([]));
        assert_eq!(
            get(&app, &anna, "/api/timeline/buckets?scope=all&order=captured").await,
            get(&app, &anna, "/api/timeline/buckets?scope=all").await
        );
    }

    #[tokio::test]
    async fn a_large_month_is_read_in_parts() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut added = Vec::new();
        // All arrive in the same second, as in an import; only one of them was taken in the month they arrived in.
        for blob in 1..=5 {
            added.push(add(&app, &anna, "personal", blob, (blob == 1).then_some(MAY + 40 * DAY)).await);
        }
        added.reverse();

        for month in ["month=2024-06&order=added", "month=2024-06"] {
            let whole = format!("/api/timeline?scope=all&{month}");
            assert_eq!(ids_in(&app, &anna, &whole).await, added);
            for (part, expected) in [
                ("&limit=2", &added[..2]),
                ("&offset=2&limit=2", &added[2..4]),
                ("&offset=4&limit=2", &added[4..]),
                ("&offset=3", &added[3..]),
                ("&offset=5&limit=2", &[]),
            ] {
                assert_eq!(ids_in(&app, &anna, &format!("{whole}{part}")).await, expected, "{part}");
            }
        }
    }

    #[tokio::test]
    async fn tells_where_it_shows_an_asset() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let first = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let burst = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        let key = add(&app, &anna, "personal", 3, Some(MAY + 40 * DAY)).await;
        let last = add(&app, &anna, "personal", 4, Some(MAY + 2)).await;
        let archived = add(&app, &anna, "personal", 5, Some(MAY + 3)).await;
        let bens = add(&app, &ben, "personal", 6, Some(MAY)).await;
        shared_with(&app, &anna, &[&ben]).await;
        let shared = add(&app, &ben, "shared", 7, Some(MAY + 4)).await;
        stack(&app, &[burst, key], key).await;
        set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", first).await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", archived).await;
        let position = |asset: Uuid, more: &str| format!("/api/timeline/positions/{asset}?scope=all{more}");

        for (asset, more, month, index) in [
            (shared, "", "2024-05", 0),
            (last, "", "2024-05", 1),
            (first, "", "2024-05", 2),
            (first, "&view=favourites", "2024-05", 0),
            (key, "", "2024-06", 0),
            // Shown as the key photo of its stack, which is of another month.
            (burst, "", "2024-06", 0),
            (archived, "&view=archive", "2024-05", 0),
            (first, "&order=added", "2024-06", 3),
        ] {
            assert_eq!(
                get(&app, &anna, &position(asset, more)).await,
                json!({ "month": month, "index": index }),
                "{asset} {more}"
            );
        }
        assert_eq!(
            get(&app, &ben, &format!("/api/timeline/positions/{shared}?scope=shared")).await,
            json!({ "month": "2024-05", "index": 0 })
        );
        for (asset, more) in [
            (archived, ""),
            (first, "&view=archive"),
            (last, "&view=favourites"),
            (first, "&place=1"),
            (first, "&person=01890a5d-ac96-774b-bcce-b302099a8059"),
            (bens, ""),
            (Uuid::now_v7(), ""),
        ] {
            let response = app.send(request(Method::GET, &position(asset, more)).session(&anna).empty()).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        }
        let signed_out = app.send(request(Method::GET, &position(first, "")).empty()).await;
        assert_eq!(signed_out.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_month_lists_its_assets_newest_first_with_what_tiles_show() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let first = add(&app, &anna, "personal", 1, Some(MAY - 14 * DAY - 43_200)).await;
        let last = add(&app, &anna, "personal", 2, Some(MAY + 17 * DAY - 43_200 - 1)).await;
        let video = add(&app, &anna, "personal", 3, Some(MAY)).await;
        add(&app, &anna, "personal", 4, Some(MAY - 14 * DAY - 43_200 - 1)).await;
        add(&app, &anna, "personal", 5, Some(MAY + 17 * DAY - 43_200)).await;
        app.sql(
            "UPDATE assets SET kind = 'video', width = 1920, height = 1080, duration_ms = 61500, favourite = 1, \
               thumbhash = X'0102FF', captured_nanos = 250000000 WHERE id = ?1",
            [video.to_string()],
        )
        .await;
        add_resource(&app, first, Uuid::now_v7(), &format!("{:064x}", 10), "alternate_photo", true).await;
        add_resource(&app, last, Uuid::now_v7(), &format!("{:064x}", 11), "paired_video", false).await;
        app.sql("UPDATE resources SET kind = 'video', metadata = '{}' WHERE role = 'paired_video'", []).await;

        let assets = get(&app, &anna, "/api/timeline?scope=all&month=2024-05").await;

        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [last, video, first]);
        let personal = app.query_text("SELECT id FROM libraries WHERE kind = 'personal'").await;
        assert_eq!(
            assets[1],
            json!({
                "id": video,
                "libraryId": personal,
                "contributorId": anna.id,
                "kind": "video",
                "aspectRatio": 1920.0 / 1080.0,
                "thumbhash": "AQL/",
                "capture": { "local": "2024-05-15T12:00:00.250000000", "offsetSeconds": 7200, "source": "offset" },
                "durationMs": 61500,
                "favourite": true,
                "livePhoto": false,
                "raw": false,
                "stack": null,
            })
        );
        assert_eq!((&assets[0]["aspectRatio"], &assets[0]["thumbhash"]), (&json!(1.0), &Value::Null));
        assert_eq!((&assets[0]["raw"], &assets[2]["raw"]), (&json!(false), &json!(true)));
        assert_eq!((&assets[0]["livePhoto"], &assets[2]["livePhoto"]), (&json!(true), &json!(false)));
        assert_eq!(get(&app, &anna, "/api/timeline?scope=all&month=2023-05").await, json!([]));
    }

    #[tokio::test]
    async fn a_month_has_the_aspect_ratios_of_its_assets_in_their_order_and_its_cities() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let wide = add(&app, &anna, "personal", 1, Some(MAY + 4)).await;
        let tall = add(&app, &anna, "personal", 2, Some(MAY + 3)).await;
        let square = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        let edge = add(&app, &anna, "personal", 4, Some(MAY + 1)).await;
        let unknown = add(&app, &anna, "personal", 5, Some(MAY)).await;
        let earlier = add(&app, &anna, "personal", 6, Some(MAY - 20 * DAY)).await;
        let first = add(&app, &anna, "personal", 7, Some(MAY - 60 * DAY)).await;
        let second = add(&app, &anna, "personal", 8, Some(MAY - 60 * DAY)).await;
        for (asset, width, height) in [(wide, 1500, 1000), (tall, 600, 1000), (square, 1000, 1000), (edge, 1250, 1000)]
        {
            app.sql("UPDATE assets SET width = ?1, height = ?2 WHERE id = ?3", (width, height, asset.to_string()))
                .await;
        }
        app.sql(
            "INSERT INTO places (id, city, city_de, country, latitude, longitude) VALUES \
               (1, 'Basel', 'Basel', 'CH', 47.56, 7.59), (2, 'Bern', NULL, 'CH', 46.95, 7.45), \
               (3, 'Chur', NULL, 'CH', 46.85, 9.53), (4, 'Geneva', 'Genf', 'CH', 46.2, 6.15), \
               (5, 'Geneva', NULL, 'US', 42.87, -76.99)",
            (),
        )
        .await;
        for (asset, place) in [(wide, 3), (tall, 2), (square, 3), (edge, 1), (earlier, 2), (first, 4), (second, 5)] {
            app.sql("UPDATE assets SET place_id = ?1 WHERE id = ?2", (place, asset.to_string())).await;
        }

        let buckets = get(&app, &anna, "/api/timeline/buckets?scope=all").await;

        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [wide, tall, square, edge, unknown]);
        assert_eq!(
            buckets,
            json!([
                {
                    "month": "2024-05",
                    "count": 5,
                    "aspects": "pUglg",
                    "places": ["Chur", "Basel"],
                    "morePlaces": 1,
                },
                { "month": "2024-04", "count": 1, "aspects": "g", "places": ["Bern"], "morePlaces": 0 },
                {
                    "month": "2024-03",
                    "count": 2,
                    "aspects": "gg",
                    "places": ["Geneva"],
                    "morePlaces": 0,
                    "de": { "places": ["Geneva", "Genf"], "morePlaces": 0 },
                },
            ])
        );
    }

    #[tokio::test]
    async fn leaves_out_the_trash_the_archive_and_assets_still_missing_their_primary_file() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let kept = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let trashed = add(&app, &anna, "personal", 2, Some(MAY)).await;
        let archived = add(&app, &anna, "personal", 3, Some(MAY)).await;
        let incomplete = add(&app, &anna, "personal", 4, Some(MAY)).await;
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), trashed.to_string()],
        )
        .await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", archived).await;
        set(&app, "UPDATE assets SET primary_resource_id = NULL WHERE id = ?1", incomplete).await;

        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [kept]);
        assert_eq!(
            get(&app, &anna, "/api/timeline/buckets?scope=all").await,
            json!([{ "month": "2024-05", "count": 1, "aspects": "g", "places": [], "morePlaces": 0 }])
        );
    }

    #[tokio::test]
    async fn the_favourites_and_the_archive_are_views_of_their_own() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let plain = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let favourite = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        let archived = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        let both = add(&app, &anna, "personal", 4, Some(MAY + 3)).await;
        let trashed = add(&app, &anna, "personal", 5, Some(MAY + 4)).await;
        let earlier = add(&app, &anna, "personal", 6, Some(MAY - 10 * DAY)).await;
        for asset in [favourite, both, trashed, earlier] {
            set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", asset).await;
        }
        for asset in [archived, both] {
            set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", asset).await;
        }
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), trashed.to_string()],
        )
        .await;

        let month = |view: &str| format!("/api/timeline?scope=all&month=2024-05&view={view}");
        assert_eq!(ids_in(&app, &anna, &month("library")).await, [favourite, plain, earlier]);
        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [favourite, plain, earlier]);
        assert_eq!(ids_in(&app, &anna, &month("favourites")).await, [favourite, earlier]);
        assert_eq!(ids_in(&app, &anna, &month("archive")).await, [both, archived]);
        assert_eq!(
            get(&app, &anna, "/api/timeline/buckets?scope=all&view=favourites").await,
            json!([{ "month": "2024-05", "count": 2, "aspects": "gg", "places": [], "morePlaces": 0 }])
        );
        assert_eq!(
            get(&app, &anna, "/api/timeline/buckets?scope=personal&view=archive").await,
            json!([{ "month": "2024-05", "count": 2, "aspects": "gg", "places": [], "morePlaces": 0 }])
        );
        assert_eq!(get(&app, &anna, "/api/timeline/buckets?scope=shared&view=archive").await, json!([]));
    }

    #[tokio::test]
    async fn a_stack_shows_in_a_view_as_its_first_asset_in_that_view() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let early = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let key = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        let late = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        stack(&app, &[early, key, late], key).await;
        set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", late).await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", early).await;

        let favourites = get(&app, &anna, "/api/timeline?scope=all&month=2024-05&view=favourites").await;
        assert_eq!(ids_in(&app, &anna, "/api/timeline?scope=all&month=2024-05&view=favourites").await, [late]);
        assert_eq!(favourites[0]["stack"]["size"], 1);
        let archive = get(&app, &anna, "/api/timeline?scope=all&month=2024-05&view=archive").await;
        assert_eq!(ids_in(&app, &anna, "/api/timeline?scope=all&month=2024-05&view=archive").await, [early]);
        assert_eq!(archive[0]["stack"]["size"], 1);
        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [key]);
    }

    #[tokio::test]
    async fn a_stack_shows_once_as_its_key_or_else_its_earliest_shown_asset() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let early = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let key = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        let late = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        let alone = add(&app, &anna, "personal", 4, Some(MAY + 3)).await;
        stack(&app, &[early, key, late], key).await;

        let assets = get(&app, &anna, "/api/timeline?scope=all&month=2024-05").await;
        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [alone, key]);
        assert_eq!(assets[1]["stack"]["size"], 3);
        assert_eq!(assets[0]["stack"], Value::Null);
        assert_eq!(get(&app, &anna, "/api/timeline/buckets?scope=all").await[0]["count"], 2);

        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", key).await;
        let assets = get(&app, &anna, "/api/timeline?scope=all&month=2024-05").await;
        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [alone, early]);
        assert_eq!(assets[1]["stack"]["size"], 2);

        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", early).await;
        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [alone, late]);
    }

    #[tokio::test]
    async fn a_stack_lists_the_assets_a_view_shows_earliest_first_with_its_key() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let early = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let key = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        let late = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        let trashed = add(&app, &anna, "personal", 4, Some(MAY + 3)).await;
        let id = stack(&app, &[late, key, early, trashed], key).await;
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), trashed.to_string()],
        )
        .await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", late).await;
        let uri = |query: &str| format!("/api/timeline/stacks/{id}?{query}");

        let shown = get(&app, &anna, &uri("scope=all")).await;
        assert_eq!(shown["id"], id.to_string());
        assert_eq!(shown["keyAssetId"], key.to_string());
        assert_eq!(ids_of(&shown["assets"]), [early, key]);
        assert_eq!(shown["assets"][1]["stack"], json!({ "id": id, "size": 2 }));

        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", key).await;
        let archive = get(&app, &anna, &uri("scope=personal&view=archive")).await;
        assert_eq!(ids_of(&archive["assets"]), [key, late]);
        assert_eq!(archive["keyAssetId"], key.to_string(), "the key is named even where the view shows another");

        for (session, query) in [(&anna, "scope=shared"), (&anna, "scope=all&view=favourites"), (&ben, "scope=all")] {
            let response = app.send(request(Method::GET, &uri(query)).session(session).empty()).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "stack_not_found".to_owned()));
        }
        let unknown = format!("/api/timeline/stacks/{}?scope=all", Uuid::now_v7());
        let response = app.send(request(Method::GET, &unknown).session(&anna).empty()).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND);
        let response = app.send(request(Method::GET, &uri("scope=all")).empty()).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
        let response = app.send(request(Method::GET, &uri("view=archive")).session(&anna).empty()).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn the_view_of_both_libraries_shows_a_file_in_both_once_from_the_shared_library() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        shared_with(&app, &anna, &[]).await;
        let personal = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let shared = add(&app, &anna, "shared", 1, Some(MAY)).await;
        let own = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        // The shared library holds the file of `paired` as the RAW of a pair.
        let paired = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        let pair = add(&app, &anna, "shared", 4, Some(MAY + 2)).await;
        add_resource(&app, pair, Uuid::now_v7(), &format!("{:064x}", 3), "alternate_photo", true).await;

        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [pair, own, shared]);
        assert_eq!(ids(&app, &anna, "personal", "2024-05").await, [paired, own, personal]);
        assert_eq!(ids(&app, &anna, "shared", "2024-05").await, [pair, shared]);
        assert_eq!(get(&app, &anna, "/api/timeline/buckets?scope=all").await[0]["count"], 3);

        // A view compares with what the shared library shows in the same view.
        let favourites = "/api/timeline?scope=all&month=2024-05&view=favourites";
        set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", personal).await;
        assert_eq!(ids_in(&app, &anna, favourites).await, [personal]);
        set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", shared).await;
        assert_eq!(ids_in(&app, &anna, favourites).await, [shared]);

        // Once the shared one is no longer shown, the personal copy is.
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), shared.to_string()],
        )
        .await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", pair).await;
        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [paired, own, personal]);
    }

    #[tokio::test]
    async fn a_scope_shows_only_libraries_the_user_is_a_member_of() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let shared = add(&app, &anna, "shared", 2, Some(MAY + 1)).await;
        let bens = add(&app, &ben, "personal", 3, Some(MAY + 2)).await;

        assert_eq!(ids(&app, &anna, "all", "2024-05").await, [shared, annas]);
        assert_eq!(ids(&app, &ben, "all", "2024-05").await, [bens, shared]);
        assert_eq!(ids(&app, &ben, "shared", "2024-05").await, [shared]);
        assert_eq!(ids(&app, &ben, "personal", "2024-05").await, [bens]);
        assert_eq!(get(&app, &cleo, "/api/timeline?scope=all&month=2024-05").await, json!([]));
        assert_eq!(get(&app, &cleo, "/api/timeline?scope=shared&month=2024-05").await, json!([]));
        assert_eq!(get(&app, &cleo, "/api/timeline/buckets?scope=shared").await, json!([]));
    }

    #[tokio::test]
    async fn rejects_malformed_queries_and_anonymous_requests() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        create_shared(&app, &anna, "Family").await;

        for uri in [
            "/api/timeline/buckets",
            "/api/timeline/buckets?scope=everything",
            "/api/timeline/buckets?scope=all&extra=1",
            "/api/timeline/buckets?scope=all&order=name",
            "/api/timeline?scope=all&month=2024-05&order=newest",
            "/api/timeline/buckets?scope=all&view=trash",
            "/api/timeline?scope=all&month=2024-05&view=Favourites",
            "/api/timeline?scope=all",
            "/api/timeline?month=2024-05",
            "/api/timeline?scope=all&month=2024-13",
            "/api/timeline?scope=all&month=2024-00",
            "/api/timeline?scope=all&month=2024-5",
            "/api/timeline?scope=all&month=24-05",
            "/api/timeline?scope=all&month=2024-05-01",
            "/api/timeline?scope=all&month=%2B024-05",
            "/api/timeline?scope=all&month=2024-05&place=Basel",
            "/api/timeline?scope=all&month=2024-05&place=-1",
            "/api/timeline?scope=all&month=2024-05&limit=0",
            "/api/timeline?scope=all&month=2024-05&offset=-1",
            "/api/timeline/buckets?scope=all&place=4294967296",
        ] {
            let response = app.send(request(Method::GET, uri).session(&anna).empty()).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{uri}"
            );
        }
        for uri in ["/api/timeline/buckets?scope=all", "/api/timeline?scope=all&month=2024-05"] {
            let response = app.send(request(Method::GET, uri).empty()).await;
            assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        }
        assert_eq!(get(&app, &anna, "/api/timeline?scope=all&month=0000-01").await, json!([]));
        assert_eq!(get(&app, &anna, "/api/timeline?scope=all&month=9999-12").await, json!([]));
    }
}
