//! Parts of a Takeout that come in one after the other.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::*;

const YEAR: &str = "Fotos von 2019";
const FIRST: &str = "takeout-20260101T120000Z-1-001.zip";
const SECOND: &str = "takeout-20260101T120000Z-1-002.zip";
/// 2019-07-01 22:30 UTC, the day after in Binz.
const TAKEN: i64 = 1_562_020_200;

/// How [`ASSETS`] tells of `Rose.jpg`, taken at [`TAKEN`] nobody knows where, which makes it the server's time.
fn rose() -> String {
    let taken = Timestamp::from_second(TAKEN).expect("a time");
    let offset = TimeZone::system().to_offset(taken);
    let local = offset.to_datetime(taken).strftime("%Y-%m-%dT%H:%M");
    format!("Rose.jpg||01|{local}{}||photo|320x240", offset.seconds())
}

/// What is said about a photo on the beach of Binz.
fn on_the_beach(title: &str, more: &Value) -> Vec<u8> {
    let mut said = json!({
        "description": "Am Strand", "favorited": true,
        "geoData": { "latitude": 54.4, "longitude": 13.6, "altitude": 2.0 },
    });
    let (Some(said), Some(more)) = (said.as_object_mut(), more.as_object()) else { panic!("objects") };
    said.extend(more.clone());
    described(title, TAKEN, &json!(said))
}

/// Brings the archives in, one import each, and returns the imports, each with its preview and its end.
async fn one_by_one(app: &TestApp, session: &Session, archives: &[(&str, &[File])]) -> Vec<(Value, Value)> {
    let mut imports = Vec::new();
    for (name, files) in archives {
        let ready = scanned(app, session, vec![(name, zipped(files))]).await;
        let done = brought(app, session, id_of(&ready), ALL).await;
        assert_eq!((done["state"].as_str(), &done["problem"]), (Some("done"), &Value::Null), "{name}: {done}");
        imports.push((ready, done));
    }
    imports
}

async fn command(app: &TestApp, session: &Session, command: &Value) {
    let body = json!({ "id": Uuid::now_v7(), "command": command });
    let answer = app.send(request(Method::POST, "/api/commands").session(session).json(&body)).await;
    assert_eq!(answer.status, StatusCode::OK, "{command}: {:?}", answer.body);
}

/// Photos, and what belongs to them in the other part.
fn torn() -> [Vec<File>; 2] {
    let beach = picture(10, &[]);
    let dated = picture(20, &["-ExifIFD:DateTimeOriginal=2019:07:01 14:00:00"]);
    [
        vec![
            file(&format!("{YEAR}/Strand.jpg"), beach.clone()),
            file(&format!("{YEAR}/Datum.jpg"), dated),
            file("Urlaub/Strand.jpg", beach),
            file("Garten/Metadaten.json", album("Garten")),
            file(&format!("{YEAR}/Rose.jpg.json"), described("Rose.jpg", TAKEN, &json!({ "archived": true }))),
        ],
        vec![
            file(&format!("{YEAR}/Strand.jpg.supplemental-metadata.json"), on_the_beach("Strand.jpg", &json!({}))),
            file(
                &format!("{YEAR}/Datum.jpg.json"),
                described("Datum.jpg", 1_546_300_800, &json!({ "archived": true })),
            ),
            file("Urlaub/Metadaten.json", album("Urlaub am Meer")),
            file("Garten/Rose.jpg", picture(30, &[])),
            file(&format!("{YEAR}/Rose.jpg"), picture(30, &[])),
        ],
    ]
}

#[tokio::test]
async fn parts_on_different_days_make_what_they_make_at_once_in_any_order() {
    let [first, second] = torn();
    let at_once = TestApp::new();
    let anna = at_once.sign_up("anna", false).await;
    let ready = scanned(&at_once, &anna, vec![(FIRST, zipped(&first)), (SECOND, zipped(&second))]).await;
    brought(&at_once, &anna, id_of(&ready), ALL).await;
    let (assets, albums) = (rows(&at_once, ASSETS).await, rows(&at_once, ALBUMS).await);
    assert_eq!(
        assets,
        [
            "Datum.jpg||01|2019-07-01T14:00||photo|320x240",
            &rose(),
            "Strand.jpg|Am Strand|10|2019-07-02T00:307200|54.4|photo|320x240",
        ]
    );
    assert_eq!(albums, ["Garten: Rose.jpg", "Urlaub am Meer: Strand.jpg"]);

    for parts in [[(FIRST, &first[..]), (SECOND, &second[..])], [(SECOND, &second[..]), (FIRST, &first[..])]] {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let imports = one_by_one(&app, &anna, &parts).await;
        assert_eq!((rows(&app, ASSETS).await, rows(&app, ALBUMS).await), (assets.clone(), albums.clone()));
        let last = &imports[1].0["preview"];
        assert_eq!((&last["withoutFile"], &last["withoutData"]), (&json!(0), &json!(0)), "{last}");
    }
}

#[tokio::test]
async fn a_later_part_tells_what_it_has_for_photos_from_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let [first, second] = torn();

    let imports = one_by_one(&app, &anna, &[(FIRST, &first), (SECOND, &second), (SECOND, &second)]).await;

    let (_, done) = &imports[0];
    assert_eq!(progress(done), json!({ "total": 3, "created": 2, "repeated": 1 }));
    let (ready, done) = &imports[1];
    assert_eq!(
        found(ready),
        json!({ "takeout": true, "photos": 1, "archived": 1, "albums": 2, "describedBefore": 2,
            "newBytes": picture(30, &[]).len() })
    );
    assert_eq!(progress(done), json!({ "total": 2, "created": 1, "repeated": 1, "updated": 2 }));
    assert_eq!(
        report(&app, &anna, id_of(ready)).await,
        [(format!("{PHOTOS}/{YEAR}/Datum.jpg.json"), "imported".to_owned(), "dateDiffers".to_owned())]
    );
    let (_, again) = &imports[2];
    assert_eq!(progress(again), json!({ "total": 2, "present": 1, "repeated": 1 }), "nothing is news twice");
}

#[tokio::test]
async fn an_edited_version_and_a_video_find_their_photo_of_an_earlier_part() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = [("Strand.jpg", 10), ("Eigen.jpg", 20), ("Live.HEIC", 30)]
        .map(|(name, seed)| file(&format!("{YEAR}/{name}"), picture(seed, &[])));
    let mut second = vec![file(&format!("{YEAR}/Live.MP4"), clip())];
    for (name, seed) in [("Strand", 11), ("Eigen", 12)] {
        second.push(file(&format!("{YEAR}/{name}-bearbeitet.jpg"), upright(seed)));
    }
    for name in ["Strand.jpg", "Eigen.jpg", "Live.HEIC"] {
        second.push(file(&format!("{YEAR}/{name}.json"), described(name, TAKEN, &json!({}))));
    }
    one_by_one(&app, &anna, &[(FIRST, &first)]).await;
    let own = app
        .query_text(
            "SELECT a.id FROM assets a JOIN resources r ON r.asset_id = a.id WHERE r.original_filename = 'Eigen.jpg'",
        )
        .await;
    command(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [own], "quarterTurns": 1 })).await;

    let imports = one_by_one(&app, &anna, &[(SECOND, &second)]).await;

    assert_eq!(progress(&imports[0].1), json!({ "total": 3, "created": 1, "extended": 2, "updated": 3 }));
    let files = rows(
        &app,
        "SELECT group_concat(r.role || ' ' || r.original_filename, ', ' ORDER BY r.role DESC) FROM resources r \
         GROUP BY r.asset_id ORDER BY 1",
    )
    .await;
    assert_eq!(
        files,
        [
            "photo Eigen-bearbeitet.jpg",
            "photo Eigen.jpg",
            "photo Live.HEIC, paired_video Live.MP4",
            "photo Strand.jpg, full_size_photo Strand-bearbeitet.jpg",
        ],
        "a photo that was edited in Elea keeps its look"
    );
}

#[tokio::test]
async fn a_later_part_leaves_what_the_user_changed_and_every_other_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let names = ["cleared.jpg", "written.jpg", "trashed.jpg", "deleted.jpg", "moved.jpg", "plain.jpg"];
    let first: Vec<File> =
        names.iter().zip(1..).map(|(name, seed)| file(&format!("{YEAR}/{name}"), picture(seed, &[]))).collect();
    let second: Vec<File> =
        names.iter().map(|name| file(&format!("{YEAR}/{name}.json"), on_the_beach(name, &json!({})))).collect();
    // The user has one of the same name from elsewhere.
    let dir = tempfile::tempdir().expect("a directory");
    app.upload(&anna, "photo", &fixtures::picture(dir.path(), "plain.jpg", 40)).await;
    app.sql("UPDATE resources SET original_filename = 'elsewhere.jpg'", []).await;
    one_by_one(&app, &anna, &[(FIRST, &first)]).await;
    let mut assets = std::collections::HashMap::new();
    for row in
        rows(&app, "SELECT r.original_filename || ' ' || a.id FROM assets a JOIN resources r ON r.asset_id = a.id")
            .await
    {
        let (name, id) = row.split_once(' ').expect("a name and an id");
        assets.insert(name.to_owned(), id.to_owned());
    }
    let of = |name: &str| assets[name].clone();
    for change in [
        json!({ "type": "setCaption", "assetId": of("cleared.jpg"), "caption": "Falsch" }),
        json!({ "type": "setCaption", "assetId": of("cleared.jpg"), "caption": null }),
        json!({ "type": "setCaption", "assetId": of("written.jpg"), "caption": "Von Anna" }),
        json!({ "type": "trash", "assetIds": [of("trashed.jpg"), of("deleted.jpg")] }),
        json!({ "type": "setLocation", "assetIds": [of("moved.jpg")], "latitude": 48.1, "longitude": 11.6 }),
    ] {
        command(&app, &anna, &change).await;
    }
    for sql in [
        "UPDATE assets SET primary_resource_id = NULL WHERE id = ?1",
        "DELETE FROM resources WHERE asset_id = ?1",
        "DELETE FROM assets WHERE id = ?1",
    ] {
        app.sql(sql, [of("deleted.jpg")]).await;
    }
    let untouched = "SELECT r.original_filename || a.seq FROM assets a JOIN resources r ON r.asset_id = a.id \
         WHERE r.original_filename IN ('elsewhere.jpg', 'trashed.jpg') ORDER BY 1";
    let before = rows(&app, untouched).await;

    let imports = one_by_one(&app, &anna, &[(SECOND, &second)]).await;

    assert_eq!(imports[0].0["preview"]["describedBefore"], 4, "{}", imports[0].0);
    assert_eq!(imports[0].1["progress"]["updated"], 4);
    assert_eq!(rows(&app, untouched).await, before);
    assert_eq!(
        rows(
            &app,
            "SELECT r.original_filename || '|' || coalesce(a.caption, '') || '|' || a.favourite || '|' || coalesce(a.latitude, '') \
             FROM assets a JOIN resources r ON r.asset_id = a.id ORDER BY 1"
        )
        .await,
        [
            "cleared.jpg||1|54.4",
            "elsewhere.jpg||0|",
            "moved.jpg|Am Strand|1|48.1",
            "plain.jpg|Am Strand|1|54.4",
            "trashed.jpg||0|",
            "written.jpg|Von Anna|1|54.4",
        ]
    );
}

#[tokio::test]
async fn a_day_brings_a_new_photo_with_what_an_earlier_part_says_and_leaves_those_from_before() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let [first, second] = torn();
    automatic::put_settled(&dir, FIRST, &zipped(&first));
    automatic::choose(&app, &anna, "", None).await;
    automatic::a_day(&app).await.expect("the first day");
    automatic::put_settled(&dir, SECOND, &zipped(&second));
    automatic::a_day(&app).await.expect("the second day");
    assert_eq!(
        rows(&app, ASSETS).await,
        ["Datum.jpg||00|2019-07-01T14:00||photo|320x240", &rose(), "Strand.jpg||00|||photo|320x240",]
    );
    assert_eq!(rows(&app, ALBUMS).await, Vec::<String>::new());
}

#[tokio::test]
async fn only_parts_of_the_same_export_belong_together() {
    let photo = [file(&format!("{YEAR}/a.jpg"), picture(1, &[]))];
    let about = [file(&format!("{YEAR}/a.jpg.json"), on_the_beach("a.jpg", &json!({})))];
    let other = "takeout-20260301T080000Z-1-002.zip";
    let captions = "SELECT coalesce(caption, '') FROM assets";
    // Another export, which may be that of somebody else, and names that do not say of which one they are.
    for (first, second) in [(FIRST, other), ("takeout-001.zip", "takeout-002.zip"), ("Fotos.zip", SECOND)] {
        for order in [[(first, &photo[..]), (second, &about[..])], [(second, &about[..]), (first, &photo[..])]] {
            let app = TestApp::new();
            let anna = app.sign_up("anna", false).await;
            one_by_one(&app, &anna, &order).await;
            assert_eq!(rows(&app, captions).await, [""], "{first} {second}");
        }
    }

    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    one_by_one(&app, &anna, &[(FIRST, &photo)]).await;
    one_by_one(&app, &ben, &[(SECOND, &about)]).await;
    assert_eq!(rows(&app, captions).await, [""], "what Ben imports is nothing to Anna's photos");

    let mixed = scanned(&app, &anna, vec![(SECOND, zipped(&about)), (other, zipped(&about))]).await;
    assert_eq!(mixed["preview"]["describedBefore"], 0);
    assert_eq!(mixed["preview"]["withoutFile"], 1);
}

#[tokio::test]
async fn an_import_that_was_taken_back_has_no_part_in_later_ones() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = [file(&format!("{YEAR}/a.jpg"), picture(1, &[]))];
    let about = [file(&format!("{YEAR}/a.jpg.json"), on_the_beach("a.jpg", &json!({})))];
    let first = one_by_one(&app, &anna, &[(FIRST, &photo)]).await;
    undone(&app, &anna, id_of(&first[0].0)).await;

    let second = one_by_one(&app, &anna, &[(SECOND, &about)]).await;

    assert_eq!((&second[0].0["preview"]["withoutFile"], progress(&second[0].1)), (&json!(1), json!({})));
    assert_eq!(app.query_i64("SELECT caption IS NULL AND trashed_at IS NOT NULL FROM assets", []).await, 1);
}

#[tokio::test]
async fn an_album_the_user_deleted_does_not_come_back_with_the_next_part() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = [
        file("Urlaub/Metadaten.json", album("Urlaub")),
        file("Urlaub/a.jpg", picture(1, &[])),
        file("Garten/Metadaten.json", album("Garten")),
        file("Garten/b.jpg", picture(2, &[])),
        file("Garten/c.jpg", picture(3, &[])),
    ];
    let second = [file("Urlaub/d.jpg", picture(4, &[])), file("Garten/e.jpg", picture(5, &[]))];
    one_by_one(&app, &anna, &[(FIRST, &first)]).await;
    let gone = app.query_text("SELECT id FROM albums WHERE name = 'Urlaub'").await;
    command(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": gone })).await;
    let taken_out =
        "DELETE FROM album_assets WHERE asset_id IN (SELECT asset_id FROM resources WHERE original_filename = 'b.jpg')";
    app.sql(taken_out, []).await;

    let imports = one_by_one(&app, &anna, &[(SECOND, &second)]).await;

    assert_eq!(imports[0].0["preview"]["albums"], 1);
    assert_eq!(rows(&app, ALBUMS).await, ["Garten: c.jpg e.jpg"]);
}
