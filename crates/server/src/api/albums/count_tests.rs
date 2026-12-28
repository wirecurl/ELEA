//! What the list of albums says of each, counted for all at once.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::http::{Method, StatusCode};
use elea_protocol::{Album, AlbumRule};
use rusqlite::Connection;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_rules::tests::person;
use crate::api::commands::tests::command;
use crate::api::libraries::tests::shared_with;
use crate::api::timeline::tests::{DAY, MAY, add, add_resource, set, stack};
use crate::db::album_counts::Counts;
use crate::db::album_counts::tests::agrees;
use crate::db::albums;
use crate::error::Error;
use crate::testing::{Session, TestApp, request};

/// Knuth's MMIX generator; its low bits repeat soon.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).expect("31 bits") % limit
    }

    fn one_in(&mut self, many: usize) -> bool {
        self.below(many) == 0
    }

    fn of<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }

    fn some<T: Clone>(&mut self, from: &[T]) -> Vec<T> {
        let some: Vec<T> = from.iter().filter(|_| self.one_in(3)).cloned().collect();
        if some.is_empty() { vec![self.of(from)] } else { some }
    }

    /// A rule with two criteria at most, so that most match something.
    fn rule(&mut self, people: &[Uuid], albums: &[Uuid], users: &[&Session]) -> Value {
        let mut rule = json!({ "version": 4, "scope": self.of(&["all", "all", "personal", "shared"]) });
        for _ in 0..=self.below(2) {
            let (criterion, value) = match self.below(15) {
                0 => ("favourites", json!(true)),
                1 => ("kind", json!(self.of(&["image", "video"]))),
                2 => {
                    rule["peopleMatch"] = json!(self.of(&["all", "any"]));
                    ("people", json!(self.some(people)))
                }
                3 => ("withoutPeople", json!(self.some(people))),
                4 => ("time", json!({ "type": "year", "year": self.of(&[2023, 2024]) })),
                5 => ("time", json!({ "type": "dates", "from": self.of(&["2024-05-16", "2024-05-18"]) })),
                6 => ("places", json!(self.some(&[1, 2]))),
                7 => ("withoutPlaces", json!(self.some(&[1, 2]))),
                8 => (
                    "cameras",
                    json!(self.some(&[json!({ "model": "Z 6" }), json!({ "make": "Maker", "model": "X" })])),
                ),
                9 => ("contributors", json!(self.some(&users.iter().map(|user| &user.id).collect::<Vec<_>>()))),
                10 => ("albums", json!(self.some(albums))),
                11 => ("rating", json!(1 + self.below(5))),
                12 => {
                    rule["keywordsMatch"] = json!(self.of(&["all", "any"]));
                    ("keywords", json!(self.some(&["see", "zoo"])))
                }
                13 => ("unrated", json!(true)),
                _ => ("collection", json!(self.of(&["selfies", "panoramas", "takenByMe", "bursts", "recentlyAdded"]))),
            };
            rule[criterion] = value;
        }
        rule
    }
}

async fn add_album(app: &TestApp, owner: &Session, name: String, rule: Option<Value>) -> Uuid {
    let album = Uuid::now_v7();
    let rule = rule.map(|rule| serde_json::from_value::<AlbumRule>(rule).expect("a rule"));
    let rule = rule.map(|rule| serde_json::to_string(&rule).expect("text"));
    app.sql(
        "INSERT INTO albums (id, user_id, name, created_at, seq, rule) VALUES (?1, ?2, ?3, 0, 1, ?4)",
        (album.to_string(), owner.id.clone(), name, rule),
    )
    .await;
    album
}

async fn add_member(app: &TestApp, album: Uuid, user: &Session, role: &'static str) {
    app.sql(
        "INSERT INTO album_members (album_id, user_id, role, added_at) VALUES (?1, ?2, ?3, 0)",
        (album.to_string(), user.id.clone(), role),
    )
    .await;
}

/// Photos of the first three of `users` in their own and the shared library, with everything a rule asks for. Returns
/// those of the personal libraries by user and those of the shared one.
async fn fill(app: &TestApp, random: &mut Random, users: &[&Session]) -> (Vec<Vec<Uuid>>, Vec<Uuid>) {
    let (mut personal, mut shared) = (vec![Vec::new(); 3], Vec::new());
    for _ in 0..60 {
        let by = random.of(&[0, 0, 0, 1, 1, 2]);
        // The third is not in the shared library.
        let library = if by < 2 && random.one_in(2) { "shared" } else { "personal" };
        let file = random.below(14);
        let taken = random.of(&[MAY - 500 * DAY, MAY, MAY + DAY, MAY + 2 * DAY, MAY + 5 * DAY]);
        let taken = (!random.one_in(8)).then_some(taken);
        let asset = add(app, users[by], library, u32::try_from(file).expect("small"), taken).await;
        if random.one_in(3) {
            let other = format!("{:064x}", (file + 1 + random.below(13)) % 14);
            add_resource(app, asset, Uuid::now_v7(), &other, "alternate_photo", true).await;
        }
        for (one_in, change) in [
            (2, "INSERT INTO asset_traits (trait, asset_id) VALUES ('selfie', ?1)"),
            (2, "INSERT INTO asset_traits (trait, asset_id) VALUES ('panorama', ?1)"),
            (3, "INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES (?1, 3, 1)"),
            (3, "INSERT INTO asset_keywords (asset_id, key, name, belongs) VALUES (?1, 'see', 'See', 1)"),
            (4, "INSERT INTO asset_keywords (asset_id, key, name, belongs) VALUES (?1, 'zoo', 'Zoo', 0)"),
            (3, "UPDATE assets SET favourite = 1 WHERE id = ?1"),
            (4, "UPDATE assets SET kind = 'video' WHERE id = ?1"),
            (3, "UPDATE assets SET place_id = 1 WHERE id = ?1"),
            (4, "UPDATE assets SET place_id = 2 WHERE id = ?1"),
            (3, "UPDATE resources SET camera_model = 'Z 6' WHERE asset_id = ?1"),
            (4, "UPDATE resources SET camera_make = 'Maker', camera_model = 'X' WHERE asset_id = ?1"),
            (3, "UPDATE assets SET captured_nanos = 5 WHERE id = ?1 AND captured_local IS NOT NULL"),
            (9, "UPDATE assets SET archived = 1 WHERE id = ?1"),
            (9, "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1"),
        ] {
            if random.one_in(one_in) {
                set(app, change, asset).await;
            }
        }
        if library == "shared" { &mut shared } else { &mut personal[by] }.push(asset);
    }
    for group in [&personal[0], &shared] {
        for members in group.chunks(3).step_by(2) {
            stack(app, members, random.of(members)).await;
            app.sql("UPDATE stacks SET burst_id = id", []).await;
        }
    }
    (personal, shared)
}

/// The list counts all albums at once and has rules of its own for copies, stacks, and what others show somebody.
#[tokio::test]
async fn agrees_with_the_albums_whoever_shares_and_hides_what() {
    for seed in 1..=3 {
        let mut random = Random(seed);
        let app = TestApp::new();
        app.sql(
            "INSERT INTO places (id, city, country, latitude, longitude) VALUES (1, 'Lyss', 'CH', 47, 7), (2, 'Biel', 'CH', 47.1, 7.2)",
            [],
        )
        .await;
        let mut users = Vec::new();
        for name in ["anna", "ben", "cleo", "dora"] {
            users.push(app.sign_up(name, false).await);
        }
        let users: Vec<&Session> = users.iter().collect();
        let (anna, ben) = (users[0], users[1]);
        shared_with(&app, anna, &[ben]).await;
        let (personal, shared) = fill(&app, &mut random, &users).await;
        let mut people = Vec::new();
        for name in ["Emil", "Frida"] {
            people.push(person(&app, Some(name), &random.some(&personal[0])).await);
            people.push(person(&app, Some(name), &random.some(&shared)).await);
        }

        let mut by_hand = Vec::new();
        for number in 0..12 {
            let owner = random.below(3);
            let album = add_album(&app, users[owner], format!("by hand {number}"), None).await;
            for (user, session) in users.iter().enumerate() {
                if user != owner && !random.one_in(3) {
                    add_member(&app, album, session, random.of(&["viewer", "contributor"])).await;
                }
            }
            // Also what the one who added it no longer sees, and of people who no longer belong to the album.
            for &asset in personal.iter().flatten().chain(&shared) {
                if random.one_in(5) {
                    app.sql(
                        "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) \
                         VALUES (?1, ?2, ?3, ?4, 0, 1)",
                        (
                            album.to_string(),
                            asset.to_string(),
                            i64::try_from(random.below(4)).expect("small"),
                            random.of(&users[..3]).id.clone(),
                        ),
                    )
                    .await;
                }
            }
            by_hand.push(album);
        }
        // More than one pass counts.
        for number in 0..75 {
            let owner = if number < 70 { anna } else { ben };
            let rule = random.rule(&people, &by_hand, &users[..2]);
            let album = add_album(&app, owner, format!("{number}: {rule}"), Some(rule)).await;
            for session in &users {
                if session.id != owner.id && random.one_in(2) {
                    add_member(&app, album, session, "viewer").await;
                }
            }
        }

        let mut showing = 0;
        for session in &users {
            showing += agrees(&app, session).await;
        }
        assert!(showing > 100, "{showing} say little");
        for &asset in personal.iter().flatten().chain(&shared) {
            for session in &users {
                if random.one_in(4) {
                    app.sql(
                        "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) \
                         VALUES (?1, ?2, 'c', 0, 1)",
                        [session.id.clone(), asset.to_string()],
                    )
                    .await;
                }
            }
        }
        for session in &users {
            agrees(&app, session).await;
        }
        app.sql("UPDATE users SET disabled_at = 1 WHERE id = ?1", [ben.id.clone()]).await;
        for session in [anna, users[2], users[3]] {
            agrees(&app, session).await;
        }
    }
}

/// `user`'s albums as the server lists them with what it knows alone.
async fn known(app: &TestApp, counts: &Arc<Counts>, session: &Session, only_known: bool) -> Vec<Album> {
    let (user, counts) = (session.id.parse().expect("an id"), Arc::clone(counts));
    let list = move |conn: &Connection| Ok::<_, Error>(albums::list(conn, user, &counts, only_known)?);
    app.store().read(list).await.expect("a list")
}

#[tokio::test]
async fn what_is_known_alone_leaves_smart_albums_uncounted_until_somebody_counted_them() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let photo = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let rule = json!({ "version": 1, "scope": "all", "kind": "image" });
    let smart = add_album(&app, &anna, "smart".to_owned(), Some(rule)).await;
    add_member(&app, smart, &ben, "viewer").await;
    let by_hand = add_album(&app, &anna, "by hand".to_owned(), None).await;
    app.sql(
        "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) VALUES (?1, ?2, 0, ?3, 0, 1)",
        [by_hand.to_string(), photo.to_string(), anna.id.clone()],
    )
    .await;
    let counts = Arc::default();
    let of = |list: &[Album], id: Uuid| {
        let album = list.iter().find(|album| album.id == id).expect("listed");
        (album.counted, album.asset_count, album.newest_local.is_some(), album.cover_asset_id)
    };

    let list = known(&app, &counts, &anna, true).await;
    assert_eq!(of(&list, smart), (false, 0, false, None));
    assert_eq!(of(&list, by_hand), (true, 1, true, Some(photo)));
    let list = known(&app, &counts, &anna, true).await;
    assert!(!of(&list, smart).0, "asking for what is known counts nothing");

    app.sql("UPDATE albums SET cover_id = ?1 WHERE rule IS NOT NULL", [photo.to_string()]).await;
    let list = known(&app, &counts, &anna, true).await;
    assert_eq!(of(&list, smart), (false, 0, false, Some(photo)), "the cover its owner chose needs no count");

    known(&app, &counts, &anna, false).await;
    for session in [&anna, &ben] {
        let list = known(&app, &counts, session, true).await;
        assert_eq!(of(&list, smart), (true, 1, true, Some(photo)), "it shows both the same");
    }

    app.sql(
        "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) VALUES (?1, ?2, 'c', 0, 1)",
        [ben.id.clone(), photo.to_string()],
    )
    .await;
    assert_eq!(of(&known(&app, &counts, &ben, true).await, smart), (false, 0, false, None), "his own count");
    assert_eq!(of(&known(&app, &counts, &ben, false).await, smart), (true, 0, false, None));
    assert_eq!(of(&known(&app, &counts, &anna, true).await, smart).1, 1, "hers stays");
}

/// Lists and commands say how far along they are as of the very state they tell, whatever else happens meanwhile.
#[tokio::test]
async fn a_list_counts_the_commands_up_to_the_number_it_is_told_as_of_and_no_other() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let album = add_album(&app, &anna, "Lake".to_owned(), None).await;
    let mut assets = Vec::new();
    for blob in 1..=150 {
        assets.push(add(&app, &anna, "personal", blob, Some(MAY)).await);
    }
    let bens = add(&app, &ben, "personal", 1000, Some(MAY)).await;
    let done = AtomicBool::new(false);

    let adding = async {
        let mut added = Vec::new();
        for asset in &assets {
            let add = json!({ "type": "addToAlbum", "albumId": album, "assetIds": [asset] });
            added.push(command(&app, &anna, &add).await.json()["seq"].as_i64().expect("a sequence number"));
        }
        done.store(true, Ordering::Relaxed);
        added
    };
    let beside = async {
        let mut favourite = false;
        while !done.load(Ordering::Relaxed) {
            favourite = !favourite;
            let change = json!({ "type": "setFavourite", "assetIds": [bens], "favourite": favourite });
            assert_eq!(command(&app, &ben, &change).await.status, StatusCode::OK);
        }
    };
    let listing = async {
        let mut lists = Vec::new();
        while !done.load(Ordering::Relaxed) {
            let list = app.send(request(Method::GET, "/api/albums").session(&anna).empty()).await.json();
            lists.push((list[0]["asOf"].as_i64(), list[0]["assetCount"].as_u64()));
        }
        lists
    };
    let (added, (), lists) = tokio::join!(adding, beside, listing);

    let numbers = "SELECT json_group_array(seq) FROM (SELECT seq FROM album_assets ORDER BY seq)";
    assert_eq!(app.query_text(numbers).await, json!(added).to_string(), "each has the number of its own change");
    assert!(lists.len() > 10, "{}", lists.len());
    for (as_of, count) in lists {
        let as_of = as_of.expect("a sequence number");
        let expected = added.iter().filter(|&&seq| seq <= as_of).count();
        assert_eq!(count, u64::try_from(expected).ok(), "as of {as_of}: {added:?}");
    }
}
