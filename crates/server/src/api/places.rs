use axum::extract::State;
use elea_protocol::{ErrorBody, Place, PlaceNames, PlaceSummary, TimelineScope};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::Auth;
use crate::db;
use crate::db::timeline::Libraries;
use crate::error::Error;
use crate::extract::Query;
use crate::geocoding;
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct PlacesQuery {
    scope: TimelineScope,
}

#[utoipa::path(
    get,
    operation_id = "list_places",
    path = "/api/places",
    tag = "places",
    security(("session" = []), ("device" = [])),
    params(PlacesQuery),
    responses(
        (status = OK, description = "The places of the assets the library timeline of the scope shows, the one with the most first", body = [PlaceSummary]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<PlacesQuery>,
) -> Result<axum::Json<Vec<PlaceSummary>>, Error> {
    let places = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            Ok::<_, Error>(db::timeline::places(conn, libraries)?)
        })
        .await?;
    Ok(axum::Json(places))
}

/// The longest name searched for, in characters.
const MAX_NAME: usize = 100;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct PlaceSearchQuery {
    /// How the name of a city or region begins, at most 100 characters; case and accents do not matter. After a comma,
    /// how the region of the city begins, or its country code.
    name: String,
}

#[utoipa::path(
    get,
    operation_id = "search_places",
    path = "/api/places/search",
    tag = "places",
    security(("session" = []), ("device" = [])),
    params(PlaceSearchQuery),
    responses(
        (status = OK, description = "Up to 20 places of the server's offline dataset whose German or English name begins so: those with exactly that name first, then the most populous, then those of the regions of that name", body = [Place]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn search(_: Auth, Query(query): Query<PlaceSearchQuery>) -> Result<axum::Json<Vec<Place>>, Error> {
    if query.name.chars().count() > MAX_NAME {
        return Err(Error::invalid_request("name has at most 100 characters"));
    }
    // The first search sorts the names, which takes longer than a request may block the runtime.
    let found = tokio::task::spawn_blocking(move || geocoding::embedded().search(&query.name))
        .await
        .map_err(Error::internal)?
        .into_iter()
        .map(|place| Place {
            id: place.id,
            city: place.city.to_owned(),
            region: place.region.map(ToOwned::to_owned),
            country_code: place.country.to_owned(),
            latitude: place.latitude,
            longitude: place.longitude,
            de: place
                .german
                .map(|(city, region)| PlaceNames { city: city.to_owned(), region: region.map(ToOwned::to_owned) }),
        })
        .collect();
    Ok(axum::Json(found))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;
    use uuid::Uuid;

    use crate::api::libraries::tests::shared_with;
    use crate::api::timeline::tests::{DAY, MAY, add, get, ids_in, set, stack};
    use crate::testing::{Session, TestApp, request};

    const BASEL: u32 = 2_661_604;
    const LISBON: u32 = 2_267_057;

    /// Puts the asset at a place, adding the place unless it is known.
    async fn at(app: &TestApp, asset: Uuid, place: u32) {
        let city = if place == BASEL { "Basel" } else { "Lisbon" };
        app.sql(
            "INSERT INTO places (id, city, region, country, latitude, longitude) \
             VALUES (?1, ?2, NULL, 'XX', 1.5, -2.5) ON CONFLICT DO NOTHING",
            (place, city),
        )
        .await;
        app.sql("UPDATE assets SET place_id = ?1, place_checked = 1 WHERE id = ?2", (place, asset.to_string())).await;
    }

    /// Each place as its city, count and cover.
    async fn places(app: &TestApp, session: &Session, scope: &str) -> Vec<(String, u64, Uuid)> {
        get(app, session, &format!("/api/places?scope={scope}"))
            .await
            .as_array()
            .expect("a list")
            .iter()
            .map(|place| {
                (
                    place["place"]["city"].as_str().expect("a city").to_owned(),
                    place["assetCount"].as_u64().expect("a count"),
                    place["coverAssetId"].as_str().and_then(|id| id.parse().ok()).expect("a cover"),
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn places_count_what_the_library_timeline_of_the_scope_shows_most_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let old = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let new = add(&app, &anna, "personal", 2, Some(MAY + DAY)).await;
        let burst = add(&app, &anna, "personal", 3, Some(MAY - DAY)).await;
        let archived = add(&app, &anna, "personal", 4, Some(MAY + 2 * DAY)).await;
        // The shared library shows the file of `copied`, so the view of both shows it once, from there.
        let copied = add(&app, &anna, "personal", 5, Some(MAY)).await;
        let shared = add(&app, &anna, "shared", 5, Some(MAY)).await;
        let bens = add(&app, &ben, "personal", 6, Some(MAY)).await;
        // Without a place.
        add(&app, &anna, "personal", 7, Some(MAY)).await;
        for asset in [old, new, burst, archived] {
            at(&app, asset, BASEL).await;
        }
        for asset in [copied, shared, bens] {
            at(&app, asset, LISBON).await;
        }
        stack(&app, &[old, burst], old).await;
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", archived).await;

        assert_eq!(places(&app, &anna, "all").await, [("Basel".to_owned(), 2, new), ("Lisbon".to_owned(), 1, shared)]);
        assert_eq!(
            places(&app, &anna, "personal").await,
            [("Basel".to_owned(), 2, new), ("Lisbon".to_owned(), 1, copied)]
        );
        assert_eq!(places(&app, &anna, "shared").await, [("Lisbon".to_owned(), 1, shared)]);
        assert_eq!(places(&app, &ben, "all").await, [("Lisbon".to_owned(), 2, bens)], "Anna's own stay hers");
        set(&app, "UPDATE assets SET thumbhash = x'0102' WHERE id = ?1", new).await;
        app.sql("UPDATE places SET city_de = 'Lissabon', region_de = NULL WHERE id = ?1", [LISBON]).await;
        let all = get(&app, &anna, "/api/places?scope=all").await;
        assert_eq!(all[1]["place"]["de"], json!({ "city": "Lissabon", "region": null }));
        let first = &all[0];
        assert_eq!(first["coverThumbhash"], "AQI=");
        assert_eq!(
            first["place"],
            json!({ "id": BASEL, "city": "Basel", "region": null, "countryCode": "XX", "latitude": 1.5, "longitude": -2.5 })
        );
    }

    #[tokio::test]
    async fn the_timeline_of_a_place_shows_only_the_assets_taken_there() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (key, other) =
            (add(&app, &anna, "personal", 1, Some(MAY)).await, add(&app, &anna, "personal", 2, Some(MAY + 1)).await);
        let elsewhere = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        let june = add(&app, &anna, "personal", 4, Some(MAY + 20 * DAY)).await;
        for asset in [other, june] {
            at(&app, asset, BASEL).await;
        }
        at(&app, key, LISBON).await;
        at(&app, elsewhere, LISBON).await;
        let burst = stack(&app, &[key, other], key).await;

        let basel = format!("place={BASEL}");
        assert_eq!(
            get(&app, &anna, &format!("/api/timeline/buckets?scope=all&{basel}")).await,
            json!([
                { "month": "2024-06", "count": 1, "aspects": "g", "places": ["Basel"], "morePlaces": 0 },
                { "month": "2024-05", "count": 1, "aspects": "g", "places": ["Basel"], "morePlaces": 0 },
            ])
        );
        // The stack's key is elsewhere, so the place shows the stack as its asset taken there.
        assert_eq!(ids_in(&app, &anna, &format!("/api/timeline?scope=all&month=2024-05&{basel}")).await, [other]);
        let stacked = get(&app, &anna, &format!("/api/timeline/stacks/{burst}?scope=all&{basel}")).await;
        assert_eq!((&stacked["assets"][0]["id"], stacked["assets"].as_array().map(Vec::len)), (&json!(other), Some(1)));
        assert_eq!(ids_in(&app, &anna, "/api/timeline?scope=all&month=2024-05&place=1").await, Vec::<Uuid>::new());
        assert_eq!(ids_in(&app, &anna, "/api/timeline?scope=all&month=2024-05").await, [elsewhere, key]);
    }

    /// Every place as `/api/places` counts it and as its own timeline shows it.
    async fn counted_and_shown(app: &TestApp, session: &Session, scope: &str) -> [Vec<(String, u64)>; 2] {
        let counted = places(app, session, scope).await.into_iter().map(|(city, count, _)| (city, count)).collect();
        let mut shown = Vec::new();
        for (city, place) in [("Basel", BASEL), ("Lisbon", LISBON)] {
            let assets =
                ids_in(app, session, &format!("/api/timeline?scope={scope}&month=2024-05&place={place}")).await;
            if !assets.is_empty() {
                shown.push((city.to_owned(), assets.len() as u64));
            }
        }
        shown.sort_by(|(a, a_count), (b, b_count)| b_count.cmp(a_count).then_with(|| a.cmp(b)));
        [counted, shown]
    }

    #[tokio::test]
    async fn a_place_counts_what_its_timeline_shows() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        shared_with(&app, &anna, &[]).await;
        // The shared library has the same file of both, one of them at another place.
        let moved = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let moved_shared = add(&app, &anna, "shared", 1, Some(MAY)).await;
        let same = add(&app, &anna, "personal", 2, Some(MAY)).await;
        let same_shared = add(&app, &anna, "shared", 2, Some(MAY)).await;
        // A burst across the border shows at both places.
        let (here, there) =
            (add(&app, &anna, "personal", 3, Some(MAY)).await, add(&app, &anna, "personal", 4, Some(MAY + 1)).await);
        for asset in [moved, same, same_shared, here] {
            at(&app, asset, BASEL).await;
        }
        for asset in [moved_shared, there] {
            at(&app, asset, LISBON).await;
        }
        stack(&app, &[here, there], here).await;

        let [basel, lisbon] = [|count| ("Basel".to_owned(), count), |count| ("Lisbon".to_owned(), count)];
        assert_eq!(counted_and_shown(&app, &anna, "all").await, [vec![basel(3), lisbon(2)], vec![basel(3), lisbon(2)]]);
        assert_eq!(
            counted_and_shown(&app, &anna, "personal").await,
            [vec![basel(3), lisbon(1)], vec![basel(3), lisbon(1)]]
        );
        assert_eq!(
            counted_and_shown(&app, &anna, "shared").await,
            [vec![basel(1), lisbon(1)], vec![basel(1), lisbon(1)]]
        );
    }

    #[tokio::test]
    async fn rejects_malformed_queries_and_anonymous_requests() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for uri in ["/api/places", "/api/places?scope=everything", "/api/places?scope=all&place=1"] {
            let response = app.send(request(Method::GET, uri).session(&anna).empty()).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        let response = app.send(request(Method::GET, "/api/places?scope=all").empty()).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
        assert_eq!(get(&app, &anna, "/api/places?scope=shared").await, json!([]));
    }

    #[tokio::test]
    async fn places_are_searched_by_name_in_the_offline_dataset() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let found = get(&app, &anna, "/api/places/search?name=m%C3%BCnchen").await;

        assert_eq!(found[0]["id"], 2_867_714);
        assert_eq!(
            (&found[0]["city"], &found[0]["region"], &found[0]["countryCode"]),
            (&json!("Munich"), &json!("Bavaria"), &json!("DE"))
        );
        assert_eq!(found[0]["de"], json!({ "city": "München", "region": "Bayern" }));
        assert_eq!(get(&app, &anna, "/api/places/search?name=").await, json!([]));
        assert_eq!(get(&app, &anna, "/api/places/search?name=zzzzz").await, json!([]));
        for uri in [
            "/api/places/search".to_owned(),
            "/api/places/search?name=a&limit=5".to_owned(),
            format!("/api/places/search?name={}", "a".repeat(101)),
        ] {
            let response = app.send(request(Method::GET, &uri).session(&anna).empty()).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        let response = app.send(request(Method::GET, "/api/places/search?name=a").empty()).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    }
}
