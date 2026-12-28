//! The placement rules, driven with metadata as the media crate would parse it, and the whole ingest with real files.

use elea_media::{Labels, MediaKind};
use elea_protocol::{LibraryKind, ResourceRole};
use uuid::Uuid;

use super::place::{Incoming, Placement, place};
use super::{ClientFacts, ImmichKey, Outcome, Uploader, ingest};
use crate::db::keys::{Key, KeyKind};
use crate::db::resources::{Capture, CaptureSource, MediaFacts, ResourceFacts};
use crate::error::Error;
use crate::jobs::Priority;
use crate::storage::Sha256;
use crate::testing::{TestApp, fixtures};

const TAKEN: i64 = 1_718_000_000;

fn image() -> MediaFacts {
    MediaFacts {
        metadata: "{}".to_owned(),
        kind: MediaKind::Image,
        mime_type: "image/jpeg".to_owned(),
        width: Some(4000),
        height: Some(3000),
        duration_ms: None,
        capture: Some(Capture { local: TAKEN, nanos: 0, offset: Some(7200), source: CaptureSource::Offset }),
        camera_make: None,
        camera_model: None,
        camera_serial: None,
        image_number: None,
        image_unique_id: None,
        content_id: None,
        burst_id: None,
        camera_raw: false,
        clip: None,
        traits: Vec::new(),
        labels: Labels::default(),
    }
}

fn video() -> MediaFacts {
    MediaFacts { kind: MediaKind::Video, mime_type: "video/quicktime".to_owned(), duration_ms: Some(2500), ..image() }
}

/// A camera's file of one exposure: `raw` picks the RAW or the processed half.
fn camera(raw: bool) -> MediaFacts {
    MediaFacts {
        camera_make: Some("FUJIFILM".to_owned()),
        camera_model: Some("X-T5".to_owned()),
        camera_serial: Some("12345".to_owned()),
        capture: Some(Capture { local: TAKEN, nanos: 340_000_000, offset: None, source: CaptureSource::Local }),
        camera_raw: raw,
        mime_type: if raw { "image/x-fujifilm-raf" } else { "image/jpeg" }.to_owned(),
        ..image()
    }
}

/// One upload; build it with the methods below and send it with [`Upload::to`].
#[derive(Clone)]
struct Upload {
    bytes: &'static str,
    role: ResourceRole,
    media: Option<MediaFacts>,
    keys: Vec<Key>,
    library: Option<LibraryKind>,
    camera_report: Option<bool>,
    client_created_at: Option<i64>,
}

fn upload(bytes: &'static str, role: ResourceRole, media: Option<MediaFacts>) -> Upload {
    Upload { bytes, role, media, keys: Vec::new(), library: None, camera_report: None, client_created_at: None }
}

fn photo(bytes: &'static str) -> Upload {
    upload(bytes, ResourceRole::Photo, Some(image()))
}

impl Upload {
    fn key(mut self, kind: KeyKind, scope: &str, key: &str) -> Self {
        self.keys.push(Key { kind, scope: scope.to_owned(), value: key.to_owned() });
        self
    }

    fn local_id(self, device: &str, id: &str) -> Self {
        self.key(KeyKind::DeviceLocal, device, id)
    }

    fn media(mut self, change: impl FnOnce(&mut MediaFacts)) -> Self {
        if let Some(media) = &mut self.media {
            change(media);
        }
        self
    }

    async fn to(&self, app: &TestApp, user: &str) -> Result<Placement, Error> {
        let incoming = Incoming {
            uploader: Uploader { user: user.parse().expect("user id"), device: None },
            sha256: Sha256::of(self.bytes.as_bytes()),
            size: 1,
            resource: ResourceFacts {
                role: self.role,
                original_filename: None,
                client_created_at: self.client_created_at,
                camera_report: self.camera_report,
                media: self.media.clone(),
                sidecar: None,
            },
            caption_cut: false,
            to: None,
            keys: self.keys.clone(),
            library: self.library,
            guest_name: None,
            priority: Priority::Upload,
            now: 0,
        };
        app.state().change(move |tx| place(tx, &incoming)).await
    }

    async fn ok(&self, app: &TestApp, user: &str) -> Placement {
        self.to(app, user).await.expect("placed")
    }
}

struct Household {
    app: TestApp,
    anna: String,
    ben: String,
    shared: String,
}

/// Anna and Ben, both members of a shared library.
async fn household() -> Household {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await.id;
    let ben = app.sign_up("ben", false).await.id;
    let shared = Uuid::now_v7().to_string();
    app.sql(
        "INSERT INTO libraries (id, kind, name, created_at, seq) VALUES (?1, 'shared', 'Family', 0, 1)",
        [shared.clone()],
    )
    .await;
    for user in [&anna, &ben] {
        app.sql(
            "INSERT INTO library_members (library_id, user_id, created_at, seq) VALUES (?1, ?2, 0, 1)",
            [shared.clone(), user.clone()],
        )
        .await;
    }
    Household { app, anna, ben, shared }
}

async fn rule(app: &TestApp, user: &str, start_date: Option<&str>, camera_only: bool) {
    app.sql(
        "INSERT INTO contribution_rules (id, user_id, start_date, camera_only, created_at) VALUES (?1, ?2, ?3, ?4, 0)",
        (Uuid::now_v7().to_string(), user.to_owned(), start_date.map(str::to_owned), camera_only),
    )
    .await;
}

async fn text(app: &TestApp, sql: &'static str, asset: Uuid) -> String {
    app.store()
        .read(move |conn| Ok::<_, Error>(conn.query_row(sql, [asset.to_string()], |row| row.get(0))?))
        .await
        .expect("SQL")
}

async fn library_of(app: &TestApp, asset: Uuid) -> String {
    text(app, "SELECT library_id FROM assets WHERE id = ?1", asset).await
}

async fn personal(app: &TestApp, user: &str) -> String {
    app.store()
        .read({
            let user = user.to_owned();
            move |conn| {
                Ok::<_, Error>(
                    conn.query_row("SELECT id FROM libraries WHERE owner_id = ?1", [user], |row| row.get(0))?,
                )
            }
        })
        .await
        .expect("SQL")
}

/// The roles of the asset's resources by bytes order of arrival, with the primary one marked by `*`.
async fn roles(app: &TestApp, asset: Uuid) -> String {
    text(
        app,
        "SELECT group_concat(r.role || CASE WHEN r.id = a.primary_resource_id THEN '*' ELSE '' END, ' ' ORDER BY r.id) \
         FROM resources r JOIN assets a ON a.id = r.asset_id WHERE a.id = ?1",
        asset,
    )
    .await
}

async fn count(app: &TestApp, sql: &'static str) -> i64 {
    app.query_i64(sql, []).await
}

#[tokio::test]
async fn a_new_photo_becomes_a_visible_asset_in_the_personal_library() {
    let Household { app, anna, .. } = household().await;

    let placed = photo("a").ok(&app, &anna).await;

    assert_eq!(placed.outcome, Outcome::Created);
    assert!(placed.derive_queued);
    assert_eq!(library_of(&app, placed.asset).await, personal(&app, &anna).await);
    assert_eq!(roles(&app, placed.asset).await, "photo*");
    assert_eq!(
        text(
            &app,
            "SELECT kind || ' ' || contributor_id || ' ' || captured_local || ' ' || captured_offset || ' ' || \
             capture_source || ' ' || width || 'x' || height || ' ' || camera_photo FROM assets WHERE id = ?1",
            placed.asset
        )
        .await,
        format!("image {anna} {TAKEN} 7200 offset 4000x3000 0")
    );
    assert_eq!(count(&app, "SELECT count(*) FROM jobs WHERE kind = 'derive' AND priority = 0").await, 1);
    let seq = app.query_i64("SELECT seq FROM assets", []).await;
    assert_eq!(*app.state().changes().borrow(), seq);
}

#[tokio::test]
async fn the_same_bytes_again_return_the_asset_the_uploader_sees() {
    let Household { app, anna, ben, .. } = household().await;
    let first = photo("a").ok(&app, &anna).await;

    let again = photo("a").ok(&app, &anna).await;
    let from_ben = photo("a").ok(&app, &ben).await;

    assert_eq!((again.asset, again.outcome, again.derive_queued), (first.asset, Outcome::AlreadyPresent, false));
    assert_eq!(from_ben.outcome, Outcome::Created, "Anna's personal asset is not Ben's");
    assert_ne!(from_ben.asset, first.asset);
    assert_eq!(count(&app, "SELECT count(*) FROM blobs").await, 1, "the bytes are kept once");
    assert_eq!(count(&app, "SELECT count(*) FROM resources").await, 2);
}

#[tokio::test]
async fn bytes_another_member_put_into_the_shared_library_return_that_asset() {
    let Household { app, anna, ben, shared } = household().await;
    rule(&app, &anna, None, false).await;
    let annas = photo("a").ok(&app, &anna).await;
    rule(&app, &ben, None, false).await;

    let bens = photo("a").ok(&app, &ben).await;

    assert_eq!(library_of(&app, annas.asset).await, shared);
    assert_eq!((bens.asset, bens.outcome), (annas.asset, Outcome::AlreadyPresent));
    assert_eq!(text(&app, "SELECT contributor_id FROM assets WHERE id = ?1", annas.asset).await, anna);
    assert_eq!(count(&app, "SELECT count(*) FROM assets").await, 1);
}

#[tokio::test]
async fn a_known_key_adds_new_bytes_and_returns_known_ones() {
    let Household { app, anna, .. } = household().await;
    let device = Uuid::now_v7().to_string();
    let original = photo("original").local_id(&device, "L1").ok(&app, &anna).await;

    let edit = upload("edit", ResourceRole::FullSizePhoto, Some(image())).local_id(&device, "L1").ok(&app, &anna).await;
    let again = photo("original").local_id(&device, "L1").ok(&app, &anna).await;
    let adjustment = upload("plist", ResourceRole::AdjustmentData, None).local_id(&device, "L1").ok(&app, &anna).await;

    assert_eq!((edit.asset, edit.outcome, edit.derive_queued), (original.asset, Outcome::Extended, true));
    assert_eq!((again.asset, again.outcome), (original.asset, Outcome::AlreadyPresent));
    assert_eq!(
        (adjustment.asset, adjustment.outcome, adjustment.derive_queued),
        (original.asset, Outcome::Extended, false)
    );
    assert_eq!(roles(&app, original.asset).await, "photo* full_size_photo adjustment_data");
}

#[tokio::test]
async fn known_bytes_under_a_new_key_record_the_key() {
    let Household { app, anna, .. } = household().await;
    let first = photo("a").ok(&app, &anna).await;
    let seq = app.query_i64("SELECT seq FROM assets", []).await;

    let again = photo("a").key(KeyKind::Cloud, &anna, "C1").ok(&app, &anna).await;

    assert_eq!((again.asset, again.outcome), (first.asset, Outcome::AlreadyPresent));
    assert_eq!(count(&app, "SELECT count(*) FROM asset_keys WHERE key = 'C1'").await, 1);
    assert!(app.query_i64("SELECT seq FROM assets", []).await > seq);
}

/// Every order in which the resources of an iOS asset can arrive ends in the same asset, visible once its photo is
/// there.
#[tokio::test]
async fn ios_resources_in_any_order_make_one_asset_shown_from_its_photo() {
    let resources = [
        ("still", ResourceRole::Photo, Some(image())),
        ("motion", ResourceRole::PairedVideo, Some(video())),
        ("raw", ResourceRole::AlternatePhoto, Some(MediaFacts { camera_raw: true, ..image() })),
        ("adjustments", ResourceRole::AdjustmentData, None),
    ];
    let orders = [[0, 1, 2, 3], [1, 0, 3, 2], [1, 2, 3, 0], [3, 2, 1, 0], [2, 0, 1, 3]];
    for order in orders {
        let Household { app, anna, .. } = household().await;
        let device = Uuid::now_v7().to_string();
        let mut asset = None;
        for (step, &index) in order.iter().enumerate() {
            let (bytes, role, media) = resources[index].clone();
            let placed = upload(bytes, role, media).local_id(&device, "L1").ok(&app, &anna).await;
            assert_eq!(placed.outcome, if step == 0 { Outcome::Created } else { Outcome::Extended }, "{order:?}");
            assert_eq!(*asset.get_or_insert(placed.asset), placed.asset, "{order:?}");
            let visible = app.query_i64("SELECT primary_resource_id IS NOT NULL FROM assets", []).await;
            assert_eq!(visible == 1, order[..=step].contains(&0), "visible once the photo is there: {order:?}");
        }
        let asset = asset.expect("an asset");
        assert_eq!(text(&app, "SELECT kind FROM assets WHERE id = ?1", asset).await, "image", "{order:?}");
        let primary = text(
            &app,
            "SELECT r.role FROM assets a JOIN resources r ON r.id = a.primary_resource_id WHERE a.id = ?1",
            asset,
        )
        .await;
        assert_eq!(primary, "photo", "{order:?}");
    }
}

#[tokio::test]
async fn a_file_that_cannot_stand_alone_needs_a_key() {
    let Household { app, anna, .. } = household().await;

    let without_key = upload("motion", ResourceRole::PairedVideo, Some(video())).to(&app, &anna).await;

    assert!(matches!(without_key, Err(Error::Client { code: "asset_key_required", .. })));
    assert_eq!(count(&app, "SELECT count(*) FROM assets").await, 0);
}

#[tokio::test]
async fn a_camera_pair_becomes_one_asset_shown_from_the_processed_file_in_either_order() {
    for raw_first in [false, true] {
        let Household { app, anna, .. } = household().await;
        let (first, second) = if raw_first { (true, false) } else { (false, true) };

        let a =
            upload(if first { "raf" } else { "jpg" }, ResourceRole::Photo, Some(camera(first))).ok(&app, &anna).await;
        let b =
            upload(if second { "raf" } else { "jpg" }, ResourceRole::Photo, Some(camera(second))).ok(&app, &anna).await;

        assert_eq!((b.asset, b.outcome), (a.asset, Outcome::Extended), "raw first: {raw_first}");
        let expected = if raw_first { "alternate_photo photo*" } else { "photo* alternate_photo" };
        assert_eq!(roles(&app, a.asset).await, expected, "raw first: {raw_first}");
        assert_eq!(text(&app, "SELECT display FROM assets WHERE id = ?1", a.asset).await, "processed");
    }
}

#[tokio::test]
async fn a_camera_pair_and_a_live_photo_come_together_after_the_first_file_was_corrected() {
    let Household { app, anna, .. } = household().await;
    let correct = "UPDATE assets SET captured_local = 0, captured_offset = NULL, capture_source = 'local', \
                   capture_fixed = 1 WHERE id = ?1";
    let live = |media: MediaFacts| MediaFacts { content_id: Some("LIVE-1".to_owned()), ..media };
    for (first, second) in [
        (camera(true), upload("jpg", ResourceRole::Photo, Some(camera(false)))),
        (live(image()), upload("mov", ResourceRole::Video, Some(live(video())))),
    ] {
        let a = upload(if first.camera_raw { "raf" } else { "heic" }, ResourceRole::Photo, Some(first))
            .ok(&app, &anna)
            .await;
        app.sql(correct, [a.asset.to_string()]).await;

        let b = second.ok(&app, &anna).await;

        assert_eq!((b.asset, b.outcome), (a.asset, Outcome::Extended));
        let time = "SELECT captured_local || ' ' || capture_source FROM assets WHERE id = ?1";
        assert_eq!(text(&app, time, a.asset).await, "0 local", "both files share the corrected time");
    }
}

#[tokio::test]
async fn camera_files_pair_only_on_proof() {
    type Change = fn(&mut MediaFacts);
    let cases: [(&str, Change); 6] = [
        ("another body", |raw| raw.camera_serial = Some("99999".to_owned())),
        ("another model", |raw| raw.camera_model = Some("X-H2".to_owned())),
        ("another subsecond", |raw| {
            raw.capture = raw.capture.map(|capture| Capture { nanos: 350_000_000, ..capture });
        }),
        ("another image number", |raw| raw.image_number = Some("0002".to_owned())),
        ("no subseconds and no number", |raw| {
            raw.capture = raw.capture.map(|capture| Capture { nanos: 0, ..capture });
        }),
        ("no camera", |raw| raw.camera_model = None),
    ];
    for (case, change) in cases {
        let Household { app, anna, .. } = household().await;
        let jpg = upload("jpg", ResourceRole::Photo, Some(camera(false)))
            .media(|jpg| {
                jpg.image_number = Some("0001".to_owned());
                if case.starts_with("no subseconds") {
                    jpg.capture = jpg.capture.map(|capture| Capture { nanos: 0, ..capture });
                    jpg.image_number = None;
                }
            })
            .ok(&app, &anna)
            .await;

        let raw = upload("raf", ResourceRole::Photo, Some(camera(true))).media(change).ok(&app, &anna).await;

        assert_eq!(raw.outcome, Outcome::Created, "{case}");
        assert_ne!(raw.asset, jpg.asset, "{case}");
    }
}

#[tokio::test]
async fn a_time_without_subseconds_pairs_when_the_image_numbers_agree() {
    let Household { app, anna, .. } = household().await;
    let no_subseconds = |media: &mut MediaFacts| {
        media.capture = media.capture.map(|capture| Capture { nanos: 0, ..capture });
        media.image_number = Some("100-0042".to_owned());
    };
    let jpg = upload("jpg", ResourceRole::Photo, Some(camera(false))).media(no_subseconds).ok(&app, &anna).await;

    let raw = upload("raf", ResourceRole::Photo, Some(camera(true))).media(no_subseconds).ok(&app, &anna).await;

    assert_eq!((raw.asset, raw.outcome), (jpg.asset, Outcome::Extended));
}

#[tokio::test]
async fn ambiguous_or_complete_pairs_take_no_further_file() {
    let Household { app, anna, .. } = household().await;
    let first = upload("jpg", ResourceRole::Photo, Some(camera(false))).ok(&app, &anna).await;
    let raw = upload("raf", ResourceRole::Photo, Some(camera(true))).ok(&app, &anna).await;
    assert_eq!(raw.asset, first.asset);

    let second_raw = upload("raf2", ResourceRole::Photo, Some(camera(true))).ok(&app, &anna).await;
    let second_jpg = upload("jpg2", ResourceRole::Photo, Some(camera(false))).ok(&app, &anna).await;
    let third_raw = upload("raf3", ResourceRole::Photo, Some(camera(true))).ok(&app, &anna).await;

    assert_eq!(second_raw.outcome, Outcome::Created, "the pair is complete");
    assert_eq!((second_jpg.asset, second_jpg.outcome), (second_raw.asset, Outcome::Extended));
    assert_eq!(third_raw.outcome, Outcome::Created, "no incomplete pair left");
}

#[tokio::test]
async fn pairs_are_matched_only_among_the_uploaders_own_assets() {
    let Household { app, anna, ben, .. } = household().await;
    rule(&app, &anna, None, false).await;
    let annas = upload("jpg", ResourceRole::Photo, Some(camera(false))).ok(&app, &anna).await;

    let bens = upload("raf", ResourceRole::Photo, Some(camera(true))).ok(&app, &ben).await;

    assert_eq!(bens.outcome, Outcome::Created);
    assert_ne!(bens.asset, annas.asset);
}

#[tokio::test]
async fn a_live_photo_from_the_desktop_pairs_by_its_content_identifier_in_either_order() {
    for video_first in [false, true] {
        let Household { app, anna, .. } = household().await;
        let still = photo("heic").media(|media| media.content_id = Some("CID-1".to_owned()));
        let motion = upload("mov", ResourceRole::Video, Some(video()))
            .media(|media| media.content_id = Some("CID-1".to_owned()));
        let (first, second) = if video_first { (&motion, &still) } else { (&still, &motion) };

        let a = first.ok(&app, &anna).await;
        let b = second.ok(&app, &anna).await;

        assert_eq!((b.asset, b.outcome), (a.asset, Outcome::Extended), "video first: {video_first}");
        let expected = if video_first { "paired_video photo*" } else { "photo* paired_video" };
        assert_eq!(roles(&app, a.asset).await, expected, "video first: {video_first}");
        assert_eq!(text(&app, "SELECT kind FROM assets WHERE id = ?1", a.asset).await, "image");
    }
}

#[tokio::test]
async fn a_key_of_an_asset_the_uploader_cannot_see_is_ignored() {
    let Household { app, anna, ben, .. } = household().await;
    let immich = |upload: Upload| upload.key(KeyKind::Immich, "immich-1", "I1");
    let annas = immich(photo("a")).ok(&app, &anna).await;

    let bens = immich(photo("b")).ok(&app, &ben).await;
    let bens_edit = immich(upload("c", ResourceRole::FullSizePhoto, Some(image()))).ok(&app, &ben).await;

    assert_eq!(bens.outcome, Outcome::Created);
    assert_ne!(bens.asset, annas.asset);
    assert_eq!(roles(&app, annas.asset).await, "photo*", "Anna's asset is untouched");
    assert_eq!(bens_edit.outcome, Outcome::Created, "the key still names Anna's asset");
    assert_eq!(
        text(&app, "SELECT asset_id FROM asset_keys WHERE key = 'I1' AND ?1 IS NOT NULL", annas.asset).await,
        annas.asset.to_string()
    );
}

#[tokio::test]
async fn a_key_of_a_shared_asset_stops_working_for_a_member_who_left() {
    let Household { app, ben, shared, .. } = household().await;
    rule(&app, &ben, None, false).await;
    let device = Uuid::now_v7().to_string();
    let shared_asset = photo("a").local_id(&device, "L1").ok(&app, &ben).await;
    assert_eq!(library_of(&app, shared_asset.asset).await, shared);
    app.sql("DELETE FROM library_members WHERE user_id = ?1 AND library_id = ?2", [ben.clone(), shared.clone()]).await;

    let after = upload("edit", ResourceRole::FullSizePhoto, Some(image())).local_id(&device, "L1").ok(&app, &ben).await;

    assert_ne!(after.asset, shared_asset.asset);
    assert_eq!(roles(&app, shared_asset.asset).await, "photo*", "the shared asset is untouched");
}

struct RuleCase {
    name: &'static str,
    rules: &'static [(Option<&'static str>, bool)],
    member: bool,
    upload: fn(Upload) -> Upload,
    shared: bool,
}

fn rule_cases() -> Vec<RuleCase> {
    let unchanged: fn(Upload) -> Upload = |upload| upload;
    vec![
        RuleCase { name: "no rule", rules: &[], member: true, upload: unchanged, shared: false },
        RuleCase { name: "everything", rules: &[(None, false)], member: true, upload: unchanged, shared: true },
        RuleCase { name: "not a member", rules: &[(None, false)], member: false, upload: unchanged, shared: false },
        RuleCase {
            name: "taken on the start date",
            rules: &[(Some("2024-06-10"), false)],
            member: true,
            upload: unchanged,
            shared: true,
        },
        RuleCase {
            name: "taken before the start date",
            rules: &[(Some("2024-06-11"), false)],
            member: true,
            upload: unchanged,
            shared: false,
        },
        RuleCase {
            name: "no capture time",
            rules: &[(Some("2000-01-01"), false)],
            member: true,
            upload: |upload| upload.media(|media| media.capture = None),
            shared: false,
        },
        RuleCase {
            name: "the client's creation time stands in",
            rules: &[(Some("2024-06-11"), false)],
            member: true,
            upload: |mut upload| {
                upload.client_created_at = Some(TAKEN + 86_400);
                upload.media(|media| media.capture = None)
            },
            shared: true,
        },
        RuleCase {
            name: "camera only, no camera named",
            rules: &[(None, true)],
            member: true,
            upload: unchanged,
            shared: false,
        },
        RuleCase {
            name: "camera only, metadata names a camera",
            rules: &[(None, true)],
            member: true,
            upload: |upload| upload.media(|media| media.camera_model = Some("iPhone 16".to_owned())),
            shared: true,
        },
        RuleCase {
            name: "camera only, the device says screenshot",
            rules: &[(None, true)],
            member: true,
            upload: |mut upload| {
                upload.camera_report = Some(false);
                upload.media(|media| media.camera_model = Some("iPhone 16".to_owned()))
            },
            shared: false,
        },
        RuleCase {
            name: "camera only, the device says camera",
            rules: &[(None, true)],
            member: true,
            upload: |mut upload| {
                upload.camera_report = Some(true);
                upload
            },
            shared: true,
        },
        RuleCase {
            name: "one of several rules",
            rules: &[(Some("2030-01-01"), false), (None, true), (Some("2024-01-01"), false)],
            member: true,
            upload: unchanged,
            shared: true,
        },
    ]
}

#[tokio::test]
async fn contribution_rules_choose_the_library_of_new_assets() {
    let cases = rule_cases();
    for case in cases {
        let Household { app, anna, shared, .. } = household().await;
        for (start, camera_only) in case.rules {
            rule(&app, &anna, *start, *camera_only).await;
        }
        if !case.member {
            app.sql(
                "DELETE FROM library_members WHERE user_id = ?1 AND library_id = ?2",
                [anna.clone(), shared.clone()],
            )
            .await;
        }

        let placed = (case.upload)(photo("a")).ok(&app, &anna).await;

        let expected = if case.shared { shared } else { personal(&app, &anna).await };
        assert_eq!(library_of(&app, placed.asset).await, expected, "{}", case.name);
        assert_eq!(text(&app, "SELECT contributor_id FROM assets WHERE id = ?1", placed.asset).await, anna);
    }
}

#[tokio::test]
async fn the_library_a_client_asks_for_overrules_the_contribution_rules() {
    let Household { app, anna, shared, .. } = household().await;
    let mut asked = photo("shared");
    asked.library = Some(LibraryKind::Shared);
    let placed = asked.ok(&app, &anna).await;
    assert_eq!(library_of(&app, placed.asset).await, shared, "without any rule");

    rule(&app, &anna, None, false).await;
    let mut asked = photo("personal");
    asked.library = Some(LibraryKind::Personal);
    let placed = asked.ok(&app, &anna).await;
    assert_eq!(library_of(&app, placed.asset).await, personal(&app, &anna).await, "against a rule for everything");

    asked.library = Some(LibraryKind::Shared);
    let again = asked.ok(&app, &anna).await;
    assert_eq!((again.asset, again.outcome), (placed.asset, Outcome::AlreadyPresent));
    assert_eq!(library_of(&app, placed.asset).await, personal(&app, &anna).await, "what is there does not move");
}

#[tokio::test]
async fn only_members_put_new_assets_into_the_shared_library() {
    let Household { app, anna, shared, .. } = household().await;
    let mut asked = photo("a");
    asked.library = Some(LibraryKind::Shared);
    app.sql("DELETE FROM library_members WHERE user_id = ?1 AND library_id = ?2", [anna.clone(), shared]).await;

    let refused = asked.to(&app, &anna).await;

    assert!(matches!(refused, Err(Error::Client { code: "not_a_member", .. })), "{refused:?}");
    assert_eq!(count(&app, "SELECT count(*) FROM assets").await, 0);
}

#[tokio::test]
async fn the_clients_creation_time_stands_in_for_a_missing_capture_time() {
    let Household { app, anna, .. } = household().await;
    let mut upload = photo("a").media(|media| media.capture = None);
    upload.client_created_at = Some(TAKEN);

    let placed = upload.ok(&app, &anna).await;

    assert_eq!(
        text(
            &app,
            "SELECT captured_local || ' ' || captured_nanos || ' ' || captured_offset || ' ' || capture_source \
             FROM assets WHERE id = ?1",
            placed.asset
        )
        .await,
        format!("{TAKEN} 0 0 client")
    );
}

#[tokio::test]
async fn photos_of_one_burst_are_stacked_with_the_earliest_as_key() {
    let Household { app, anna, .. } = household().await;
    let frame = |bytes, nanos| {
        photo(bytes).media(move |media| {
            media.burst_id = Some("BURST-1".to_owned());
            media.capture = media.capture.map(|capture| Capture { nanos, ..capture });
        })
    };

    let second = frame("2", 200_000_000).ok(&app, &anna).await;
    assert_eq!(count(&app, "SELECT count(*) FROM stacks").await, 0, "one photo is no stack");
    let first = frame("1", 100_000_000).ok(&app, &anna).await;
    let third = frame("3", 300_000_000).ok(&app, &anna).await;
    let other = photo("x").ok(&app, &anna).await;

    assert_eq!(count(&app, "SELECT count(*) FROM stacks WHERE kind = 'burst'").await, 1);
    let key =
        text(&app, "SELECT key_asset_id FROM stacks WHERE burst_id = 'BURST-1' AND ?1 IS NOT NULL", first.asset).await;
    assert_eq!(key, first.asset.to_string(), "the earliest when the stack formed, kept as more arrive");
    for asset in [first.asset, second.asset, third.asset] {
        assert_eq!(
            text(&app, "SELECT s.burst_id FROM assets a JOIN stacks s ON s.id = a.stack_id WHERE a.id = ?1", asset)
                .await,
            "BURST-1"
        );
    }
    assert_eq!(text(&app, "SELECT coalesce(stack_id, '-') FROM assets WHERE id = ?1", other.asset).await, "-");
}

async fn real_upload(
    app: &TestApp,
    user: &str,
    file: &std::path::Path,
    facts: ClientFacts,
) -> Result<super::Ingested, Error> {
    let bytes = std::fs::read(file).expect("fixture");
    let staged = app.state().storage().stage(bytes.as_slice(), u64::MAX).await.expect("stage");
    let uploader = Uploader { user: user.parse().expect("user id"), device: None };
    ingest(app.state(), staged, uploader, facts, Priority::Upload).await
}

fn facts(role: ResourceRole) -> ClientFacts {
    ClientFacts {
        role,
        original_filename: None,
        created_at: None,
        device_local_id: None,
        cloud_id: None,
        immich: None,
        camera_photo: None,
        library: None,
    }
}

#[tokio::test]
async fn ingests_a_real_photo_with_its_metadata_and_filename() {
    let Household { app, anna, .. } = household().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = fixtures::picture(dir.path(), "IMG_0001.jpg", 0);
    fixtures::tag(
        &file,
        &["-DateTimeOriginal=2024:06:10 08:15:30", "-SubSecTimeOriginal=25", "-Make=Apple", "-Model=iPhone 16"],
    );

    let ingested = real_upload(
        &app,
        &anna,
        &file,
        ClientFacts { original_filename: Some("DCIM/100APPLE/IMG_0001.JPG".to_owned()), ..facts(ResourceRole::Photo) },
    )
    .await
    .expect("ingest");

    assert_eq!(ingested.outcome, Outcome::Created);
    assert_eq!(
        text(
            &app,
            "SELECT r.original_filename || ' ' || r.mime_type || ' ' || r.camera_model || ' ' || r.captured_nanos || ' ' \
             || a.width || 'x' || a.height || ' ' || a.camera_photo || ' ' || json_extract(r.metadata, '$.\"IFD0:Make\"') \
             FROM resources r JOIN assets a ON a.id = r.asset_id WHERE a.id = ?1",
            ingested.asset
        )
        .await,
        "IMG_0001.JPG image/jpeg iPhone 16 250000000 320x240 1 Apple"
    );
    let sha256 = Sha256::of(&std::fs::read(&file).expect("fixture"));
    assert!(app.state().storage().original_path(sha256).is_file());
    assert_eq!(std::fs::read_dir(app.state().config().data_dir.join("tmp")).expect("tmp").count(), 0);
}

#[tokio::test]
async fn two_uploads_of_the_same_file_at_once_make_one_blob_and_one_asset() {
    let Household { app, anna, .. } = household().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = fixtures::picture(dir.path(), "a.jpg", 0);

    let (a, b) = tokio::join!(
        real_upload(&app, &anna, &file, facts(ResourceRole::Photo)),
        real_upload(&app, &anna, &file, facts(ResourceRole::Photo))
    );

    let (a, b) = (a.expect("first"), b.expect("second"));
    assert_eq!(a.asset, b.asset);
    let mut outcomes = [a.outcome, b.outcome];
    outcomes.sort_by_key(|outcome| *outcome != Outcome::Created);
    assert_eq!(outcomes, [Outcome::Created, Outcome::AlreadyPresent]);
    assert_eq!(count(&app, "SELECT count(*) FROM blobs").await, 1);
    assert_eq!(count(&app, "SELECT count(*) FROM assets").await, 1);
    assert_eq!(count(&app, "SELECT count(*) FROM resources").await, 1);
}

#[tokio::test]
async fn rejects_files_that_are_not_media_or_do_not_fit_their_role() {
    let Household { app, anna, .. } = household().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let text_file = dir.path().join("notes.txt");
    std::fs::write(&text_file, "not a photo").expect("text file");
    let picture = fixtures::picture(dir.path(), "a.jpg", 0);

    let not_media = real_upload(&app, &anna, &text_file, facts(ResourceRole::Photo)).await;
    let wrong_role = real_upload(&app, &anna, &picture, facts(ResourceRole::Video)).await;

    assert!(matches!(not_media, Err(Error::Client { code: "unsupported_media", .. })));
    assert!(matches!(wrong_role, Err(Error::Client { code: "role_mismatch", .. })));
    assert_eq!(count(&app, "SELECT count(*) FROM blobs").await, 0);
    assert_eq!(std::fs::read_dir(app.state().config().data_dir.join("tmp")).expect("tmp").count(), 0);
}

#[tokio::test]
async fn checks_the_keys_a_client_gives() {
    let Household { app, anna, .. } = household().await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let picture = fixtures::picture(dir.path(), "a.jpg", 0);

    for facts in [
        ClientFacts { device_local_id: Some("L1".to_owned()), ..facts(ResourceRole::Photo) },
        ClientFacts { cloud_id: Some(String::new()), ..facts(ResourceRole::Photo) },
        ClientFacts { cloud_id: Some("x".repeat(513)), ..facts(ResourceRole::Photo) },
        ClientFacts { cloud_id: Some("a\nb".to_owned()), ..facts(ResourceRole::Photo) },
        ClientFacts {
            immich: Some(ImmichKey { source: Uuid::now_v7(), id: "I1".to_owned() }),
            ..facts(ResourceRole::Photo)
        },
    ] {
        let result = real_upload(&app, &anna, &picture, facts.clone()).await;
        assert!(matches!(result, Err(Error::Client { code: "invalid_asset_key", .. })), "{facts:?}");
    }
    assert_eq!(count(&app, "SELECT count(*) FROM assets").await, 0);
}

#[test]
fn original_filenames_keep_only_a_safe_last_component() {
    use super::filename;

    assert_eq!(filename("IMG_0001.HEIC").as_deref(), Some("IMG_0001.HEIC"));
    assert_eq!(filename("C:\\Users\\anna\\Pictures\\a b.jpg").as_deref(), Some("a b.jpg"));
    assert_eq!(filename("../../etc/passwd").as_deref(), Some("passwd"));
    assert_eq!(filename("bad\u{0}name\n.jpg").as_deref(), Some("badname.jpg"));
    assert_eq!(filename("Ü".repeat(200).as_str()).map(|name| name.len()), Some(254));
    for empty in ["", "dir/", "..", ".", " \t"] {
        assert_eq!(filename(empty), None, "{empty:?}");
    }
}

#[tokio::test]
async fn an_asset_shows_its_edit_or_on_request_its_raw() {
    let Household { app, anna, .. } = household().await;
    let device = Uuid::now_v7().to_string();
    let raw_photo = MediaFacts { camera_raw: true, ..image() };
    let asset = photo("original").local_id(&device, "L1").ok(&app, &anna).await.asset;
    upload("raw", ResourceRole::AlternatePhoto, Some(raw_photo.clone())).local_id(&device, "L1").ok(&app, &anna).await;
    upload("edit", ResourceRole::FullSizePhoto, Some(image())).local_id(&device, "L1").ok(&app, &anna).await;
    let raw_only = upload("raw only", ResourceRole::Photo, Some(raw_photo)).ok(&app, &anna).await.asset;
    let shown =
        |asset: Uuid| app.store().read(move |conn| Ok::<_, Error>(crate::db::assets::display_source(conn, asset)?));

    assert_eq!(shown(asset).await.expect("read").map(|source| source.sha256), Some(Sha256::of(b"edit")));
    app.sql("UPDATE assets SET display = 'raw' WHERE id = ?1", [asset.to_string()]).await;
    assert_eq!(shown(asset).await.expect("read").map(|source| source.sha256), Some(Sha256::of(b"raw")));
    assert_eq!(shown(raw_only).await.expect("read").map(|source| source.sha256), Some(Sha256::of(b"raw only")));
}

/// The size and duration of the asset.
async fn size(app: &TestApp, asset: Uuid) -> String {
    text(app, "SELECT concat_ws(' ', width, height, duration_ms) FROM assets WHERE id = ?1", asset).await
}

fn sized(media: MediaFacts, width: u32, height: u32) -> MediaFacts {
    MediaFacts { width: Some(width), height: Some(height), ..media }
}

#[tokio::test]
async fn an_asset_has_the_size_of_what_it_shows_whatever_comes_first() {
    let app = TestApp::new();
    let raw = MediaFacts { camera_raw: true, ..sized(image(), 6000, 4000) };
    let files = [
        photo("original"),
        upload("edit", ResourceRole::FullSizePhoto, Some(sized(image(), 2000, 2500))),
        upload("raw", ResourceRole::AlternatePhoto, Some(raw)),
        upload("motion", ResourceRole::PairedVideo, Some(sized(video(), 1920, 1080))),
        upload("changes", ResourceRole::AdjustmentData, None),
    ];
    for first in 0..files.len() {
        for step in 1..files.len() {
            // Each in a library of its own, as a file comes into one only once.
            let user = app.sign_up(&format!("user-{first}-{step}"), false).await.id;
            let device = Uuid::now_v7().to_string();
            let mut asset = None;
            for place in 0..files.len() {
                let file = files[(first + place * step) % files.len()].clone();
                asset = Some(file.local_id(&device, "L1").ok(&app, &user).await.asset);
            }
            assert_eq!(size(&app, asset.expect("an asset")).await, "2000 2500", "from {first} in steps of {step}");
        }
    }
}

#[tokio::test]
async fn a_later_edit_gives_the_asset_its_size() {
    let Household { app, anna, .. } = household().await;
    let device = Uuid::now_v7().to_string();
    let asset = photo("original").local_id(&device, "L1").ok(&app, &anna).await.asset;
    assert_eq!(size(&app, asset).await, "4000 3000");
    let clip = upload("clip", ResourceRole::Video, Some(video())).local_id(&device, "L2").ok(&app, &anna).await.asset;
    assert_eq!(size(&app, clip).await, "4000 3000 2500");

    for (bytes, width, height) in [("first", 2000, 2500), ("second", 1000, 3000)] {
        let edit = upload(bytes, ResourceRole::FullSizePhoto, Some(sized(image(), width, height)));
        edit.local_id(&device, "L1").ok(&app, &anna).await;
        assert_eq!(size(&app, asset).await, format!("{width} {height}"));
    }
    upload("unreadable", ResourceRole::FullSizePhoto, None).local_id(&device, "L1").ok(&app, &anna).await;
    assert_eq!(size(&app, asset).await, "1000 3000", "a file nobody could read is not shown");

    let trimmed = MediaFacts { duration_ms: Some(900), ..sized(video(), 1080, 1080) };
    upload("trimmed", ResourceRole::FullSizeVideo, Some(trimmed)).local_id(&device, "L2").ok(&app, &anna).await;
    assert_eq!(size(&app, clip).await, "1080 1080 900");
}
