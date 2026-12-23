use axum::extract::State;
use elea_protocol::{ErrorBody, Memory, MemoryAssets, Paging, TimelineScope};
use serde::Deserialize;
use time::Date;
use utoipa::IntoParams;

use super::Window;
use crate::auth::Auth;
use crate::db;
use crate::db::timeline::Libraries;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct MemoriesQuery {
    scope: TimelineScope,
    /// The day to remember, `YYYY-MM-DD`: today where the client is.
    date: Date,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct MemoryQuery {
    scope: TimelineScope,
    /// The day to remember, `YYYY-MM-DD`: today where the client is.
    date: Date,
    /// How many assets to skip; none when left out.
    #[serde(default)]
    offset: Option<u32>,
    /// 1 to 500; 100 when left out.
    #[serde(default)]
    limit: Option<u32>,
}

#[utoipa::path(
    get,
    operation_id = "list_memories",
    path = "/api/memories",
    tag = "memories",
    security(("session" = []), ("device" = [])),
    params(MemoriesQuery),
    responses(
        (status = OK, description = "The earlier years with assets taken on the day that the library timeline of the scope shows, the latest first", body = [Memory]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<MemoriesQuery>,
) -> Result<axum::Json<Vec<Memory>>, Error> {
    let memories = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            Ok::<_, Error>(db::memories::list(conn, libraries, query.date)?)
        })
        .await?;
    Ok(axum::Json(memories))
}

#[utoipa::path(
    get,
    operation_id = "memory_assets",
    path = "/api/memories/{year}",
    tag = "memories",
    security(("session" = []), ("device" = [])),
    params(("year" = i32, Path, description = "A year before the day's"), MemoryQuery),
    responses(
        (status = OK, description = "The assets taken on the day in that year, newest first; none when it has no memory", body = MemoryAssets),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn assets(
    State(state): State<AppState>,
    auth: Auth,
    Path(year): Path<i32>,
    Query(query): Query<MemoryQuery>,
) -> Result<axum::Json<MemoryAssets>, Error> {
    let Window { offset, limit } = Window::of(Paging { offset: query.offset, limit: query.limit })?;
    if year >= query.date.year() {
        return Err(Error::invalid_request("a memory is of an earlier year"));
    }
    let assets = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            Ok::<_, Error>(db::memories::assets(conn, libraries, query.date, year, offset, limit)?)
        })
        .await?;
    Ok(axum::Json(assets))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use time::{Date, Month};
    use uuid::Uuid;

    use crate::api::timeline::tests::{add, get, ids_of, set, stack};
    use crate::api::{command, move_to, shared_with};
    use crate::testing::{Session, TestApp, request};

    const NONE: [Uuid; 0] = [];

    /// A local time as the database stores it.
    fn at(year: i32, month: Month, day: u8, (hour, minute, second): (u8, u8, u8)) -> i64 {
        Date::from_calendar_date(year, month, day)
            .and_then(|date| date.with_hms(hour, minute, second))
            .expect("a time")
            .assume_utc()
            .unix_timestamp()
    }

    /// Noon on 23 December, the day most tests ask for.
    fn december(year: i32) -> i64 {
        at(year, Month::December, 23, (12, 0, 0))
    }

    /// The years of the memories of `date` with how many assets each has.
    async fn years(app: &TestApp, session: &Session, scope: &str, date: &str) -> Vec<(i64, u64)> {
        get(app, session, &format!("/api/memories?scope={scope}&date={date}"))
            .await
            .as_array()
            .expect("a list")
            .iter()
            .map(|memory| (memory["year"].as_i64().expect("a year"), memory["count"].as_u64().expect("a count")))
            .collect()
    }

    async fn ids(app: &TestApp, session: &Session, scope: &str, date: &str, year: i32) -> Vec<Uuid> {
        let page = get(app, session, &format!("/api/memories/{year}?scope={scope}&date={date}")).await;
        assert_eq!(page["hasMore"], false);
        ids_of(&page["assets"])
    }

    #[tokio::test]
    async fn remembers_each_earlier_year_with_photos_of_the_day_the_latest_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let old = add(&app, &anna, "personal", 1, Some(december(1968))).await;
        let early = add(&app, &anna, "personal", 2, Some(december(2023))).await;
        let late = add(&app, &anna, "personal", 3, Some(december(2023) + 60)).await;
        add(&app, &anna, "personal", 4, Some(at(2022, Month::December, 24, (12, 0, 0)))).await;
        add(&app, &anna, "personal", 5, Some(at(2022, Month::November, 23, (12, 0, 0)))).await;
        for (blob, year) in [(6, 2026), (7, 2027)] {
            add(&app, &anna, "personal", blob, Some(december(year))).await;
        }

        let memories = get(&app, &anna, "/api/memories?scope=all&date=2026-12-23").await;

        assert_eq!(memories.as_array().map(Vec::len), Some(2), "not the day's own year and none after it");
        let latest = &memories[0];
        assert_eq!((&latest["year"], &latest["count"]), (&json!(2023), &json!(2)));
        assert_eq!((&latest["firstDay"], &latest["lastDay"]), (&json!("2023-12-23"), &json!("2023-12-23")));
        assert_eq!(ids_of(&latest["cover"]), [late, early]);
        assert_eq!((&memories[1]["year"], &memories[1]["count"]), (&json!(1968), &json!(1)));
        assert_eq!(ids(&app, &anna, "all", "2026-12-23", 2023).await, [late, early]);
        assert_eq!(ids(&app, &anna, "all", "2026-12-23", 1968).await, [old]);
        assert_eq!(ids(&app, &anna, "all", "2026-12-23", 2022).await, NONE);
        let timeline = get(&app, &anna, "/api/timeline?scope=all&month=2023-12").await;
        assert_eq!(latest["cover"], timeline, "the assets as the timeline shows them");
    }

    #[tokio::test]
    async fn an_asset_belongs_to_the_day_the_clock_showed_where_it_was_taken() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let day = |time| at(2023, Month::December, 23, time);
        add(&app, &anna, "personal", 1, Some(day((0, 0, 0)) - 1)).await;
        let first = add(&app, &anna, "personal", 2, Some(day((0, 0, 0)))).await;
        let last = add(&app, &anna, "personal", 3, Some(day((23, 59, 59)))).await;
        add(&app, &anna, "personal", 4, Some(day((23, 59, 59)) + 1)).await;
        // In UTC the first was taken on the 22nd and the last on the 24th.
        set(&app, "UPDATE assets SET captured_offset = 46800 WHERE id = ?1", first).await;
        set(&app, "UPDATE assets SET captured_offset = -39600, captured_nanos = 999999999 WHERE id = ?1", last).await;

        assert_eq!(ids(&app, &anna, "all", "2026-12-23", 2023).await, [last, first]);
        assert_eq!(years(&app, &anna, "all", "2026-12-22").await, [(2023, 1)]);
        assert_eq!(years(&app, &anna, "all", "2026-12-24").await, [(2023, 1)]);
    }

    #[tokio::test]
    async fn the_29_february_is_remembered_every_year() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let february = |year, day| Some(at(year, Month::February, day, (12, 0, 0)));
        let before = add(&app, &anna, "personal", 1, february(2024, 28)).await;
        let leap = add(&app, &anna, "personal", 2, february(2024, 29)).await;
        let common = add(&app, &anna, "personal", 3, february(2023, 28)).await;
        add(&app, &anna, "personal", 4, Some(at(2024, Month::March, 1, (0, 0, 0)))).await;

        let memories = get(&app, &anna, "/api/memories?scope=all&date=2026-02-28").await;
        assert_eq!(
            (&memories[0]["firstDay"], &memories[0]["lastDay"]),
            (&json!("2024-02-28"), &json!("2024-02-29")),
            "a common year remembers it with the 28th"
        );
        assert_eq!(ids(&app, &anna, "all", "2026-02-28", 2024).await, [leap, before]);
        assert_eq!(ids(&app, &anna, "all", "2026-02-28", 2023).await, [common]);
        assert_eq!(years(&app, &anna, "all", "2026-03-01").await, [(2024, 1)]);

        assert_eq!(years(&app, &anna, "all", "2028-02-28").await, [(2024, 1), (2023, 1)]);
        assert_eq!(ids(&app, &anna, "all", "2028-02-28", 2024).await, [before]);
        assert_eq!(years(&app, &anna, "all", "2028-02-29").await, [(2024, 1)]);
        assert_eq!(ids(&app, &anna, "all", "2028-02-29", 2024).await, [leap]);
        assert_eq!(ids(&app, &anna, "all", "2028-02-29", 2023).await, NONE);
    }

    #[tokio::test]
    async fn leaves_out_what_the_timeline_does_and_assets_without_a_capture_time() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let kept = add(&app, &anna, "personal", 1, Some(december(2023))).await;
        let trashed = add(&app, &anna, "personal", 2, Some(december(2023))).await;
        let archived = add(&app, &anna, "personal", 3, Some(december(2022))).await;
        let incomplete = add(&app, &anna, "personal", 4, Some(december(2021))).await;
        // It arrived on 23 December 2020.
        let undated = add(&app, &anna, "personal", 5, None).await;
        app.sql("UPDATE assets SET created_at = ?1 WHERE id = ?2", (december(2020), undated.to_string())).await;
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;
        command(&app, &anna, &json!({ "type": "setArchived", "assetIds": [archived], "archived": true })).await;
        set(&app, "UPDATE assets SET primary_resource_id = NULL WHERE id = ?1", incomplete).await;

        assert_eq!(years(&app, &anna, "all", "2026-12-23").await, [(2023, 1)]);
        assert_eq!(ids(&app, &anna, "all", "2026-12-23", 2023).await, [kept]);
        for year in [2022, 2021, 2020] {
            assert_eq!(ids(&app, &anna, "all", "2026-12-23", year).await, NONE, "{year}");
        }

        command(&app, &anna, &json!({ "type": "trash", "assetIds": [kept] })).await;
        assert_eq!(years(&app, &anna, "all", "2026-12-23").await, []);
        command(&app, &anna, &json!({ "type": "restore", "assetIds": [kept, trashed] })).await;
        assert_eq!(years(&app, &anna, "all", "2026-12-23").await, [(2023, 2)]);
    }

    #[tokio::test]
    async fn a_stack_counts_once_on_the_day_of_the_photo_it_shows_as() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let midnight = at(2023, Month::December, 24, (0, 0, 0));
        let early = add(&app, &anna, "personal", 1, Some(midnight - 2)).await;
        let key = add(&app, &anna, "personal", 2, Some(midnight - 1)).await;
        let late = add(&app, &anna, "personal", 3, Some(midnight)).await;
        stack(&app, &[early, key, late], key).await;

        let memories = get(&app, &anna, "/api/memories?scope=all&date=2026-12-23").await;
        assert_eq!(memories[0]["count"], 1);
        assert_eq!(ids_of(&memories[0]["cover"]), [key]);
        assert_eq!(memories[0]["cover"][0]["stack"]["size"], 3);
        assert_eq!(years(&app, &anna, "all", "2026-12-24").await, []);

        app.sql("UPDATE stacks SET key_asset_id = ?1", [late.to_string()]).await;
        assert_eq!(years(&app, &anna, "all", "2026-12-23").await, []);
        assert_eq!(ids(&app, &anna, "all", "2026-12-24", 2023).await, [late]);
    }

    #[tokio::test]
    async fn a_member_sees_the_shared_library_and_nothing_of_anyone_elses_own() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = add(&app, &anna, "personal", 1, Some(december(2023))).await;
        let shared = add(&app, &anna, "shared", 2, Some(december(2023) + 1)).await;
        let secret = add(&app, &anna, "personal", 3, Some(december(2020))).await;
        let bens = add(&app, &ben, "personal", 4, Some(december(2022))).await;
        let day = "2026-12-23";

        assert_eq!(years(&app, &anna, "all", day).await, [(2023, 2), (2020, 1)]);
        assert_eq!(ids(&app, &anna, "personal", day, 2023).await, [annas]);
        assert_eq!(ids(&app, &anna, "shared", day, 2023).await, [shared]);
        assert_eq!(years(&app, &ben, "all", day).await, [(2023, 1), (2022, 1)]);
        let bens_view = get(&app, &ben, &format!("/api/memories?scope=all&date={day}")).await;
        assert_eq!(ids_of(&bens_view[0]["cover"]), [shared]);
        assert_eq!(ids(&app, &ben, "all", day, 2022).await, [bens]);
        assert_eq!(ids(&app, &ben, "all", day, 2020).await, NONE);
        assert_eq!(years(&app, &ben, "shared", day).await, [(2023, 1)]);
        for scope in ["all", "personal", "shared"] {
            assert_eq!(years(&app, &cleo, scope, day).await, [], "{scope}");
            assert_eq!(ids(&app, &cleo, scope, day, 2023).await, NONE, "{scope}");
        }

        assert_eq!(move_to(&app, &anna, &[secret], "shared").await.status, StatusCode::NO_CONTENT);
        assert_eq!(years(&app, &ben, "all", day).await, [(2023, 1), (2022, 1), (2020, 1)]);
        assert_eq!(ids(&app, &ben, "all", day, 2020).await, [secret]);
        assert_eq!(years(&app, &cleo, "all", day).await, []);
    }

    #[tokio::test]
    async fn a_file_in_both_libraries_is_remembered_once() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        shared_with(&app, &anna, &[]).await;
        let personal = add(&app, &anna, "personal", 1, Some(december(2023))).await;
        let shared = add(&app, &anna, "shared", 1, Some(december(2023))).await;

        assert_eq!(years(&app, &anna, "all", "2026-12-23").await, [(2023, 1)]);
        assert_eq!(ids(&app, &anna, "all", "2026-12-23", 2023).await, [shared]);
        assert_eq!(ids(&app, &anna, "personal", "2026-12-23", 2023).await, [personal]);
    }

    #[tokio::test]
    async fn the_cover_has_three_assets_with_favourites_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut taken = Vec::new();
        for index in 0..5 {
            taken.push(add(&app, &anna, "personal", index, Some(december(2023) + i64::from(index))).await);
        }
        command(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [taken[1]], "favourite": true })).await;

        let memories = get(&app, &anna, "/api/memories?scope=all&date=2026-12-23").await;

        assert_eq!(memories[0]["count"], 5);
        assert_eq!(ids_of(&memories[0]["cover"]), [taken[1], taken[4], taken[3]]);
    }

    #[tokio::test]
    async fn a_large_memory_comes_in_pages() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut newest_first = Vec::new();
        for index in 0..101 {
            newest_first.insert(0, add(&app, &anna, "personal", index, Some(december(2023) + i64::from(index))).await);
        }
        let page = async |query: &str| {
            let page = get(&app, &anna, &format!("/api/memories/2023?scope=all&date=2026-12-23{query}")).await;
            (ids_of(&page["assets"]), page["hasMore"].clone())
        };

        assert_eq!(page("").await, (newest_first[..100].to_vec(), json!(true)), "100 unless asked otherwise");
        assert_eq!(page("&offset=100").await, (newest_first[100..].to_vec(), json!(false)));
        assert_eq!(page("&offset=1&limit=2").await, (newest_first[1..3].to_vec(), json!(true)));
        assert_eq!(page("&limit=101").await, (newest_first.clone(), json!(false)));
        assert_eq!(page("&offset=101").await, (vec![], json!(false)));
    }

    #[tokio::test]
    async fn an_empty_library_has_no_memories() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for scope in ["all", "personal", "shared"] {
            assert_eq!(get(&app, &anna, &format!("/api/memories?scope={scope}&date=2026-12-23")).await, json!([]));
        }
        let page = get(&app, &anna, "/api/memories/2023?scope=all&date=2026-12-23").await;
        assert_eq!(page, json!({ "assets": [], "hasMore": false }));
    }

    #[tokio::test]
    async fn rejects_malformed_queries_and_anonymous_requests() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        for uri in [
            "/api/memories",
            "/api/memories?scope=all",
            "/api/memories?date=2026-12-23",
            "/api/memories?scope=everything&date=2026-12-23",
            "/api/memories?scope=all&date=2026-02-29",
            "/api/memories?scope=all&date=2026-13-01",
            "/api/memories?scope=all&date=2026-12",
            "/api/memories?scope=all&date=today",
            "/api/memories?scope=all&date=2026-12-23T00:00:00Z",
            "/api/memories?scope=all&date=2026-12-23&user=ben",
            "/api/memories/2023?scope=all",
            "/api/memories/2023?scope=all&date=2026-02-29",
            "/api/memories/2023?scope=all&date=2026-12-23&limit=0",
            "/api/memories/2023?scope=all&date=2026-12-23&limit=501",
            "/api/memories/2023?scope=all&date=2026-12-23&offset=-1",
            "/api/memories/2026?scope=all&date=2026-12-23",
            "/api/memories/2027?scope=all&date=2026-12-23",
            "/api/memories/last?scope=all&date=2026-12-23",
        ] {
            let response = app.send(request(Method::GET, uri).session(&anna).empty()).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{uri}"
            );
        }
        for uri in ["/api/memories?scope=all&date=2026-12-23", "/api/memories/2023?scope=all&date=2026-12-23"] {
            let response = app.send(request(Method::GET, uri).empty()).await;
            assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        }
        assert_eq!(get(&app, &anna, "/api/memories?scope=all&date=0000-01-01").await, Value::Array(Vec::new()));
        assert_eq!(get(&app, &anna, "/api/memories?scope=all&date=9999-12-31").await, Value::Array(Vec::new()));
    }
}
