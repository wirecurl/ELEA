use axum::extract::State;
use elea_protocol::{
    CollectionProgress, CollectionSummary, ErrorBody, ReadSoFar, Recognition, RecognitionState, TimelineScope,
};
use rusqlite::Connection;
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::Auth;
use crate::codes::READER;
use crate::db;
use crate::db::sight::Libraries;
use crate::error::Error;
use crate::extract::Query;
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct CollectionsQuery {
    scope: TimelineScope,
}

#[utoipa::path(
    get,
    operation_id = "list_collections",
    path = "/api/collections",
    tag = "collections",
    security(("session" = []), ("device" = [])),
    params(CollectionsQuery),
    responses(
        (status = OK, description = "The collections with something outside the archive in the scope, always in the same order", body = [CollectionSummary]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<CollectionsQuery>,
) -> Result<axum::Json<Vec<CollectionSummary>>, Error> {
    let store = state.store().clone();
    let list = move |conn: &Connection| {
        Ok::<_, Error>(db::collections::list(conn, auth.user, query.scope, state.collections())?)
    };
    let collections = store.read(list).await?;
    Ok(axum::Json(collections))
}

#[utoipa::path(
    get,
    operation_id = "show_collection_progress",
    path = "/api/collections/progress",
    tag = "collections",
    security(("session" = []), ("device" = [])),
    params(CollectionsQuery),
    responses(
        (status = OK, description = "How far recognising what the photos of the scope show is", body = CollectionProgress),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn progress(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<CollectionsQuery>,
) -> Result<axum::Json<CollectionProgress>, Error> {
    let rule = state.search().set().contents.id;
    let (searches, contents, qr_codes) = state
        .store()
        .read(move |conn| {
            let libraries = Libraries::of(conn, auth.user, query.scope)?;
            Ok::<_, Error>((
                db::settings::smart_search_enabled(conn)?,
                db::reading::contents(conn, libraries, rule)?,
                db::reading::codes(conn, libraries, READER)?,
            ))
        })
        .await?;
    let contents = if searches {
        let ready = state.search().models().ready();
        recognition(contents, ready, state.search().runtime_error().is_some())
    } else {
        Recognition { state: RecognitionState::Off, photos: contents }
    };
    let qr_codes = recognition(qr_codes, true, state.codes().runtime_error().is_some());
    Ok(axum::Json(CollectionProgress { contents, qr_codes }))
}

fn recognition(photos: ReadSoFar, ready: bool, failing: bool) -> Recognition {
    let state = if photos.read >= photos.total {
        RecognitionState::Complete
    } else if !ready {
        RecognitionState::ModelMissing
    } else if failing {
        RecognitionState::Unavailable
    } else {
        RecognitionState::Working
    };
    Recognition { state, photos }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use axum::http::{Method, StatusCode};
    use jiff::civil::Date;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::move_to;
    use crate::api::commands::edit_tests::{applied, draw, photo, set as edited, turned};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::{leave, shared_with};
    use crate::api::timeline::tests::{DAY, MAY, add, add_resource, get, ids_in, set, stack};
    use crate::db;
    use crate::jobs::search::tests::derived;
    use crate::jobs::{Job, run_now};
    use crate::testing::{Session, TestApp, request};

    const COLLECTIONS: [&str; 15] = [
        "recentlyAdded",
        "recentlyEdited",
        "takenByMe",
        "videos",
        "livePhotos",
        "selfies",
        "panoramas",
        "bursts",
        "screenshots",
        "raw",
        "documents",
        "receipts",
        "handwriting",
        "illustrations",
        "qrCodes",
    ];

    async fn is(app: &TestApp, asset: Uuid, kind: &str) {
        app.sql("INSERT INTO asset_traits (trait, asset_id) VALUES (?1, ?2)", [kind.to_owned(), asset.to_string()])
            .await;
    }

    /// The names of the collections with something in the scope, each with its count and cover.
    async fn listed(app: &TestApp, session: &Session, scope: &str) -> Vec<(String, u64, Uuid)> {
        let collections = get(app, session, &format!("/api/collections?scope={scope}")).await;
        let read = |entry: &Value| {
            Some((
                entry["collection"].as_str()?.to_owned(),
                entry["assetCount"].as_u64()?,
                entry["coverAssetId"].as_str()?.parse().ok()?,
            ))
        };
        collections.as_array().expect("a list").iter().map(|entry| read(entry).expect("a collection")).collect()
    }

    /// What the timeline of the collection shows, newest first.
    async fn holds(app: &TestApp, session: &Session, scope: &str, collection: &str) -> Vec<Uuid> {
        let query = format!("scope={scope}&collection={collection}");
        let buckets = get(app, session, &format!("/api/timeline/buckets?{query}")).await;
        let mut assets = Vec::new();
        for bucket in buckets.as_array().expect("months") {
            let month = bucket["month"].as_str().expect("a month");
            let shown = ids_in(app, session, &format!("/api/timeline?{query}&month={month}")).await;
            assert_eq!(bucket["count"], shown.len(), "{collection} in {month}");
            for (index, asset) in shown.iter().enumerate() {
                let position = get(app, session, &format!("/api/timeline/positions/{asset}?{query}")).await;
                assert_eq!(position, json!({ "month": month, "index": index }), "{collection}");
            }
            assets.extend(shown);
        }
        assets
    }

    /// The list says of every collection what its timeline shows, and leaves out the empty ones.
    async fn agrees(app: &TestApp, session: &Session, scope: &str) {
        let mut expected = Vec::new();
        for collection in COLLECTIONS {
            let assets = holds(app, session, scope, collection).await;
            if let Some(first) = assets.first() {
                expected.push((collection.to_owned(), assets.len() as u64, *first));
            }
        }
        assert_eq!(listed(app, session, scope).await, expected);
    }

    #[tokio::test]
    async fn an_empty_library_has_no_collections() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        assert_eq!(get(&app, &anna, "/api/collections?scope=all").await, json!([]));
        for collection in COLLECTIONS {
            assert_eq!(holds(&app, &anna, "all", collection).await, Vec::<Uuid>::new());
        }
    }

    #[tokio::test]
    async fn each_holds_what_fits_and_nothing_else() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let mut photos = Vec::new();
        for number in 0..14 {
            photos.push(add(&app, &anna, "personal", number, Some(MAY - i64::from(number) * DAY)).await);
        }
        let [plain, video, live, selfie, panorama, screenshot, raw, burst, other, shows @ ..] = &photos[..] else {
            unreachable!()
        };
        let [plain, video, live, selfie, panorama, screenshot, raw, burst, other] =
            [plain, video, live, selfie, panorama, screenshot, raw, burst, other].map(|asset| *asset);
        app.sql("UPDATE assets SET camera_photo = 0 WHERE id <> ?1", [plain.to_string()]).await;
        set(&app, "UPDATE assets SET kind = 'video' WHERE id = ?1", video).await;
        is(&app, live, "live").await;
        for kind in ["selfie", "panorama"] {
            is(&app, panorama, kind).await;
        }
        is(&app, selfie, "selfie").await;
        is(&app, screenshot, "screenshot").await;
        is(&app, raw, "raw").await;
        for (asset, kind) in shows.iter().zip(["document", "receipt", "handwriting", "illustration", "qr_code"]) {
            is(&app, *asset, kind).await;
        }
        is(&app, shows[1], "handwriting").await;
        stack(&app, &[burst, other], burst).await;
        let bens = add(&app, &ben, "personal", 20, Some(MAY)).await;
        is(&app, bens, "selfie").await;

        let expected: [(&str, &[Uuid]); 15] = [
            ("recentlyAdded", &[]),
            ("recentlyEdited", &[]),
            ("takenByMe", &[plain]),
            ("videos", &[video]),
            ("livePhotos", &[live]),
            ("selfies", &[selfie, panorama]),
            ("panoramas", &[panorama]),
            ("bursts", &[burst]),
            ("screenshots", &[screenshot]),
            ("raw", &[raw]),
            ("documents", &shows[..1]),
            ("receipts", &shows[1..2]),
            ("handwriting", &shows[1..3]),
            ("illustrations", &shows[3..4]),
            ("qrCodes", &shows[4..]),
        ];
        for (collection, assets) in expected {
            assert_eq!(holds(&app, &anna, "all", collection).await, assets, "{collection}");
        }
        agrees(&app, &anna, "all").await;
        let archive = json!({ "type": "setArchived", "assetIds": [selfie, screenshot], "archived": true });
        assert_eq!(command(&app, &anna, &archive).await.status, StatusCode::OK);
        assert_eq!(holds(&app, &anna, "all", "selfies").await, [panorama]);
        agrees(&app, &anna, "all").await;
        assert_eq!(holds(&app, &ben, "all", "selfies").await, [bens]);
        assert_eq!(listed(&app, &anna, "shared").await, [], "she has no shared library");
    }

    async fn progress(app: &TestApp, session: &Session, scope: &str) -> Value {
        get(app, session, &format!("/api/collections/progress?scope={scope}")).await
    }

    fn recognition(state: &str, read: u64, total: u64) -> Value {
        json!({ "state": state, "photos": { "read": read, "total": total } })
    }

    #[tokio::test]
    async fn how_far_recognising_is_counts_only_what_one_sees() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        assert_eq!(progress(&app, &anna, "all").await["contents"], recognition("complete", 0, 0));
        let own = derived(&app, &anna, dir.path(), "red").await;
        let shared = derived(&app, &anna, dir.path(), "blue").await;
        move_to(&app, &anna, &[shared], "shared").await;
        assert_eq!(progress(&app, &anna, "all").await["contents"], recognition("modelMissing", 0, 2));

        app.install_models();
        run_now(app.state(), Job::Embed).await.expect("embedded");
        assert_eq!(progress(&app, &anna, "all").await["contents"], recognition("working", 0, 2));
        run_now(app.state(), Job::SortContents).await.expect("sorted");
        app.sql("DELETE FROM photo_contents WHERE asset_id = ?1", [own.to_string()]).await;
        assert_eq!(progress(&app, &anna, "all").await["contents"], recognition("working", 1, 2));
        assert_eq!(progress(&app, &ben, "all").await["contents"], recognition("complete", 1, 1), "hers is none of his");
        assert_eq!(progress(&app, &anna, "shared").await["contents"], recognition("complete", 1, 1));

        app.sql("UPDATE settings SET smart_search_enabled = 0", []).await;
        assert_eq!(progress(&app, &ben, "all").await["contents"], recognition("off", 1, 1));
        assert_eq!(progress(&app, &ben, "all").await["qrCodes"], recognition("working", 0, 1), "goes on without it");
        run_now(app.state(), Job::ReadCodes).await.expect("read");
        assert_eq!(progress(&app, &ben, "all").await["qrCodes"], recognition("complete", 1, 1));
        app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id", []).await;
        assert_eq!(progress(&app, &ben, "all").await["qrCodes"], recognition("complete", 0, 0));
    }

    #[tokio::test]
    async fn what_cannot_run_is_said() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        derived(&app, &anna, dir.path(), "red").await;
        app.state().search().embed_text("red").await.expect("a running process");
        app.state().codes().read(dir.path().join("elsewhere.jpg")).await.expect_err("out of its reach");
        assert_eq!(progress(&app, &anna, "all").await["qrCodes"], recognition("working", 0, 1));

        app.state().search().crash_for_test();
        app.state().codes().crash_for_test();
        app.state().search().embed_text("blue").await.expect_err("it was killed");
        app.state().codes().read(dir.path().join("elsewhere.jpg")).await.expect_err("it was killed");

        let both = progress(&app, &anna, "all").await;
        assert_eq!(both["contents"], recognition("unavailable", 0, 1));
        assert_eq!(both["qrCodes"], recognition("unavailable", 0, 1));
        let anonymous = app.send(request(Method::GET, "/api/collections/progress?scope=all").empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn of_those_taken_at_once_the_first_of_the_timeline_is_the_cover() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for number in 0..3 {
            let photo = add(&app, &anna, "personal", number, Some(MAY)).await;
            is(&app, photo, "selfie").await;
        }
        agrees(&app, &anna, "all").await;
    }

    /// See [`elea_protocol::Collection`].
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cases {
        assets: Vec<CaseAsset>,
        stacks: Vec<CaseStack>,
        shown: Vec<Shown>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    #[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
    struct CaseAsset {
        name: String,
        taken: String,
        file: u32,
        library: Option<String>,
        by: Option<String>,
        #[serde(default)]
        video: bool,
        #[serde(default)]
        taken_by_contributor: bool,
        #[serde(default)]
        traits: Vec<String>,
        #[serde(default)]
        archived: bool,
        #[serde(default)]
        trashed: bool,
        stack: Option<String>,
        added: Option<i64>,
        #[serde(default)]
        edited: HashMap<String, i64>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CaseStack {
        name: String,
        kind: String,
        key: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Shown {
        scope: String,
        collection: String,
        assets: Vec<String>,
    }

    #[tokio::test]
    async fn shows_what_the_cases_for_clients_say() {
        let cases: Cases =
            serde_json::from_str(include_str!("../../../protocol/collection-cases.json")).expect("cases");
        let app = TestApp::new();
        let users =
            HashMap::from([("anna", app.sign_up("anna", false).await), ("ben", app.sign_up("ben", false).await)]);
        let anna = &users["anna"];
        shared_with(&app, anna, &[&users["ben"]]).await;
        let now = db::now();
        let midnight = now - now.rem_euclid(DAY);
        let mut ids = HashMap::new();
        let mut stacks: HashMap<String, Vec<Uuid>> = HashMap::new();
        for asset in cases.assets {
            let by = &users[asset.by.as_deref().unwrap_or("anna")];
            let taken: Date = asset.taken.parse().expect("a date");
            let noon = taken.duration_since(Date::constant(1970, 1, 1)).as_secs() + DAY / 2;
            let id = add(&app, by, asset.library.as_deref().unwrap_or("personal"), asset.file, Some(noon)).await;
            app.sql(
                "UPDATE assets SET kind = ?2, camera_photo = ?3, archived = ?4, \
                   trashed_at = CASE WHEN ?5 THEN 1 END, trashed_by = CASE WHEN ?5 THEN contributor_id END, \
                   created_at = ?6 WHERE id = ?1",
                (
                    id.to_string(),
                    if asset.video { "video" } else { "image" },
                    asset.taken_by_contributor,
                    asset.archived,
                    asset.trashed,
                    midnight + asset.added.unwrap_or(-400 * DAY),
                ),
            )
            .await;
            for kind in &asset.traits {
                is(&app, id, if kind == "qrCode" { "qr_code" } else { kind }).await;
            }
            if !asset.edited.is_empty() {
                set(&app, "INSERT INTO edits (asset_id, settings, state) VALUES (?1, '{}', 'pending')", id).await;
            }
            for (user, at) in asset.edited {
                let entry =
                    "INSERT INTO edit_history (asset_id, user_id, created_at, action) VALUES (?1, ?2, ?3, 'edited')";
                app.sql(entry, (id.to_string(), users[&*user].id.clone(), midnight + at)).await;
            }
            if let Some(name) = asset.stack {
                stacks.entry(name).or_default().push(id);
            }
            assert!(ids.insert(asset.name, id).is_none(), "each has a name of its own");
        }
        for CaseStack { name, kind, key } in cases.stacks {
            let id = Uuid::now_v7().to_string();
            app.sql(
                "INSERT INTO stacks (id, library_id, kind, burst_id, key_asset_id, created_at, seq) \
                 SELECT ?1, library_id, ?2, CASE WHEN ?2 = 'burst' THEN 'b' END, id, 0, 1 FROM assets WHERE id = ?3",
                [id.clone(), kind, ids[&key].to_string()],
            )
            .await;
            for member in &stacks[&name] {
                app.sql("UPDATE assets SET stack_id = ?1 WHERE id = ?2", [id.clone(), member.to_string()]).await;
            }
        }

        for Shown { scope, collection, assets } in cases.shown {
            let expected: Vec<Uuid> = assets.iter().map(|name| ids[name]).collect();
            assert_eq!(holds(&app, anna, &scope, &collection).await, expected, "{collection} of {scope}");
        }
        for scope in ["all", "personal", "shared"] {
            agrees(&app, anna, scope).await;
        }
    }

    /// Has `session` hide one asset alone. The command would take its copies and the rest of its stack along.
    async fn mark_hidden(app: &TestApp, session: &Session, asset: Uuid) {
        app.sql(
            "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) VALUES (?1, ?2, 'c', 0, 1)",
            [session.id.clone(), asset.to_string()],
        )
        .await;
        app.sql("UPDATE sequence SET value = value + 1", []).await;
    }

    #[tokio::test]
    async fn the_archive_and_the_trash_stay_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let [shown, archived, trashed] = [1, 2, 3].map(|number| (number, Some(MAY + i64::from(number) * DAY)));
        let shown = add(&app, &anna, "personal", shown.0, shown.1).await;
        let archived = add(&app, &anna, "personal", archived.0, archived.1).await;
        let trashed = add(&app, &anna, "personal", trashed.0, trashed.1).await;
        for asset in [shown, archived, trashed] {
            is(&app, asset, "screenshot").await;
        }
        set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", archived).await;
        set(&app, "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", trashed).await;

        assert_eq!(holds(&app, &anna, "all", "screenshots").await, [shown]);
        agrees(&app, &anna, "all").await;
        let of_archive = "/api/timeline?scope=all&view=archive&collection=screenshots&month=2024-05";
        assert_eq!(ids_in(&app, &anna, of_archive).await, [archived]);
    }

    #[tokio::test]
    async fn a_stack_shows_as_what_fits_of_it_and_a_copy_only_once() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let key = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let selfie = add(&app, &anna, "personal", 2, Some(MAY + 1)).await;
        let later = add(&app, &anna, "personal", 3, Some(MAY + 2)).await;
        stack(&app, &[key, selfie, later], key).await;
        let copy = add(&app, &anna, "personal", 4, Some(MAY + DAY)).await;
        let shared = add(&app, &ben, "shared", 4, Some(MAY + DAY)).await;
        for asset in [selfie, later, copy, shared] {
            is(&app, asset, "selfie").await;
        }

        assert_eq!(holds(&app, &anna, "all", "selfies").await, [shared, selfie]);
        assert_eq!(holds(&app, &anna, "personal", "selfies").await, [copy, selfie]);
        assert_eq!(holds(&app, &anna, "shared", "selfies").await, [shared]);
        assert_eq!(holds(&app, &anna, "all", "bursts").await, [key]);
        assert_eq!(holds(&app, &anna, "all", "takenByMe").await, [copy, key], "hers, although Ben shares it, too");
        assert_eq!(holds(&app, &ben, "all", "takenByMe").await, [shared]);
        for session in [&anna, &ben] {
            for scope in ["all", "personal", "shared"] {
                agrees(&app, session, scope).await;
            }
        }
        let uri = "/api/timeline?scope=all&month=2024-05&collection=selfies";
        assert_eq!(get(&app, &anna, uri).await[1]["stack"]["size"], 2, "of the three");
    }

    /// The list counts all collections at once and has rules of its own for copies and stacks.
    #[tokio::test]
    async fn agrees_with_the_timelines_however_copies_and_stacks_meet() {
        for seed in 1..=3_u64 {
            let mut state = seed;
            // Knuth's MMIX generator; its low bits repeat soon.
            let mut below = move |limit: u64| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 33) % limit
            };
            let app = TestApp::new();
            let anna = app.sign_up("anna", false).await;
            let ben = app.sign_up("ben", false).await;
            shared_with(&app, &anna, &[&ben]).await;
            let mut personal = Vec::new();
            let mut shared = Vec::new();
            for _ in 0..40 {
                let (by, library, group) = match below(5) {
                    0 | 1 => (&anna, "personal", &mut personal),
                    2 => (&ben, "personal", &mut Vec::new()),
                    3 => (&anna, "shared", &mut shared),
                    _ => (&ben, "shared", &mut shared),
                };
                let file = u32::try_from(below(12)).expect("small");
                let taken = MAY + i64::try_from(below(6)).expect("small") * DAY;
                let asset = add(&app, by, library, file, (below(8) > 0).then_some(taken)).await;
                if below(3) == 0 {
                    let other = (u64::from(file) + 1 + below(11)) % 12;
                    add_resource(&app, asset, Uuid::now_v7(), &format!("{other:064x}"), "alternate_photo", true).await;
                }
                for kind in ["selfie", "panorama", "screenshot"] {
                    if below(2) == 0 {
                        is(&app, asset, kind).await;
                    }
                }
                match below(9) {
                    0 => set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", asset).await,
                    1 => {
                        let trash = "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1";
                        set(&app, trash, asset).await;
                    }
                    2 => set(&app, "UPDATE assets SET kind = 'video' WHERE id = ?1", asset).await,
                    _ => {}
                }
                group.push(asset);
            }
            for members in [&personal, &shared].into_iter().flat_map(|group| group.chunks(3).step_by(2)) {
                stack(&app, members, members[usize::try_from(below(3)).expect("small") % members.len()]).await;
                app.sql("UPDATE stacks SET burst_id = id", []).await;
            }

            for session in [&anna, &ben] {
                for scope in ["all", "personal", "shared"] {
                    agrees(&app, session, scope).await;
                }
            }
            for asset in personal.into_iter().chain(shared) {
                for session in [&anna, &ben] {
                    if below(4) == 0 {
                        mark_hidden(&app, session, asset).await;
                    }
                }
            }
            for session in [&anna, &ben] {
                for scope in ["all", "personal", "shared"] {
                    agrees(&app, session, scope).await;
                }
            }
        }
    }

    #[tokio::test]
    async fn a_shared_photo_somebody_hides_leaves_their_own_copy_in_the_collections() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let own = add(&app, &anna, "personal", 1, Some(MAY)).await;
        let shared = add(&app, &ben, "shared", 1, Some(MAY)).await;
        for asset in [own, shared] {
            is(&app, asset, "selfie").await;
        }
        assert_eq!(holds(&app, &anna, "all", "selfies").await, [shared]);

        mark_hidden(&app, &anna, shared).await;

        assert_eq!(holds(&app, &anna, "all", "selfies").await, [own]);
        assert_eq!(holds(&app, &anna, "shared", "selfies").await, Vec::<Uuid>::new());
        assert_eq!(holds(&app, &ben, "all", "selfies").await, [shared]);
        for session in [&anna, &ben] {
            agrees(&app, session, "all").await;
        }
    }

    #[tokio::test]
    async fn taken_by_me_is_neither_from_a_guest_nor_taken_over() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let guests = add(&app, &ben, "personal", 1, Some(MAY)).await;
        set(&app, "UPDATE assets SET guest_name = 'Cleo' WHERE id = ?1", guests).await;
        add(&app, &anna, "shared", 2, Some(MAY + DAY)).await;
        let own = add(&app, &ben, "shared", 3, Some(MAY + 2 * DAY)).await;
        assert_eq!(holds(&app, &ben, "all", "takenByMe").await, [own]);

        assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);

        assert_eq!(get(&app, &ben, "/api/timeline?scope=all&month=2024-05").await.as_array().map(Vec::len), Some(3));
        let kept = get(&app, &ben, "/api/timeline?scope=all&month=2024-05&collection=takenByMe").await;
        let captured: Vec<&str> =
            kept.as_array().expect("a list").iter().filter_map(|asset| asset["capture"]["local"].as_str()).collect();
        assert_eq!(captured, ["2024-05-17T12:00:00.000000000"], "the copy of his own");
        let synced = get(&app, &ben, "/api/sync").await;
        let taken: Vec<bool> = synced["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .filter_map(|asset| asset["takenByContributor"].as_bool())
            .collect();
        assert_eq!(taken.iter().filter(|taken| **taken).count(), 1, "clients are told the same: {synced:#}");
    }

    #[tokio::test]
    async fn recently_added_goes_by_arrival_and_thirty_days_back() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let now = db::now();
        let midnight = now - now.rem_euclid(DAY);
        let mut assets = Vec::new();
        for (number, arrived) in [(1, midnight - 30 * DAY - 1), (2, midnight - 30 * DAY), (3, now - DAY), (4, now)] {
            // The later it arrived, the longer ago it was taken.
            let asset = add(&app, &anna, "personal", number, Some(MAY - i64::from(number) * DAY)).await;
            app.sql("UPDATE assets SET created_at = ?1 WHERE id = ?2", (arrived, asset.to_string())).await;
            assets.push(asset);
        }

        assert_eq!(holds(&app, &anna, "all", "recentlyAdded").await, [assets[3], assets[2], assets[1]]);
        agrees(&app, &anna, "all").await;
    }

    #[tokio::test]
    async fn recently_edited_holds_what_each_edited_themselves_and_still_shows_an_edit() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let mut photos = Vec::new();
        for seed in 1..=5 {
            photos.push(photo(&app, &anna, seed).await);
        }
        for (ago, asset) in (0..).step_by(100).zip(&photos) {
            app.sql("UPDATE assets SET created_at = created_at - ?1 WHERE id = ?2", (ago, asset.to_string())).await;
        }
        assert_eq!(move_to(&app, &anna, &photos, "shared").await.status, StatusCode::NO_CONTENT);
        let [annas, bens, both, undone, reset] = photos[..] else { unreachable!() };
        for asset in [annas, both, undone, reset] {
            applied(&app, &anna, &edited(asset, &turned(1))).await;
        }
        for asset in [bens, both] {
            applied(&app, &ben, &edited(asset, &turned(2))).await;
        }
        let edits = "UPDATE edit_history SET created_at = created_at - ?1 WHERE asset_id = ?2 AND user_id = ?3";
        app.sql(edits, (60, both.to_string(), anna.id.clone())).await;
        app.sql(edits, (120, both.to_string(), ben.id.clone())).await;
        let again = applied(&app, &anna, &edited(undone, &turned(3))).await;
        assert_eq!(holds(&app, &anna, "all", "recentlyEdited").await.len(), 4);

        let back = json!({ "type": "undoPhotoEdit", "commandId": again });
        assert_eq!(command(&app, &anna, &back).await.status, StatusCode::OK);
        app.sql(edits, (31 * DAY, undone.to_string(), anna.id.clone())).await;
        applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [reset] })).await;

        assert_eq!(holds(&app, &anna, "all", "recentlyEdited").await, [annas, both], "by when she edited them");
        assert_eq!(holds(&app, &ben, "all", "recentlyEdited").await, [bens, both]);
        agrees(&app, &anna, "all").await;
        draw(&app, annas).await;
        assert_eq!(holds(&app, &anna, "all", "recentlyEdited").await, [annas, both], "drawn or not");
        for (session, own) in [(&anna, [annas, both, undone]), (&ben, [bens, both, both])] {
            let synced = get(&app, session, "/api/sync").await;
            for asset in synced["assets"].as_array().expect("assets") {
                let id: Uuid = asset["id"].as_str().and_then(|id| id.parse().ok()).expect("an id");
                assert_eq!(asset["ownEditAt"].is_string(), own.contains(&id), "{asset:#}");
            }
        }
    }

    #[tokio::test]
    async fn what_tiles_say_of_live_photos_and_raws_is_what_the_collections_hold() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let live = app.live_photo(&token).await;
        let still = photo(&app, &anna, 1).await;
        assert_eq!(holds(&app, &anna, "all", "livePhotos").await, [live]);

        applied(&app, &anna, &edited(live, &turned(1))).await;
        draw(&app, live).await;
        assert_eq!(holds(&app, &anna, "all", "livePhotos").await, Vec::<Uuid>::new(), "an edited photo stands still");

        assert_eq!(holds(&app, &anna, "all", "raw").await, Vec::<Uuid>::new());
        add_resource(&app, still, Uuid::now_v7(), &format!("{:064x}", 77), "alternate_photo", true).await;
        app.store()
            .write(move |tx| Ok::<_, crate::error::Error>(db::assets::refresh(tx, still).map(drop)?))
            .await
            .expect("refreshed");
        assert_eq!(holds(&app, &anna, "all", "raw").await, [still]);
    }

    #[tokio::test]
    async fn refuses_unknown_collections_and_strangers() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        for uri in [
            "/api/collections",
            "/api/collections?scope=all&view=archive",
            "/api/timeline/buckets?scope=all&collection=pets",
        ] {
            let refused = app.send(request(Method::GET, uri).session(&anna).empty()).await;
            assert_eq!(
                (refused.status, refused.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{uri}"
            );
        }
        let stranger = app.send(request(Method::GET, "/api/collections?scope=all").empty()).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
    }
}
