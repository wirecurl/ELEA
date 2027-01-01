//! What belongs together by what is known of it, by the same rules as on the server: a collection holds what fits now.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use elea_protocol::{AssetSummary, Collection, PhotoContent, ResourceRole};
use rusqlite::Connection;

use super::stacks::{Group, NEXT_COLUMN, Rank, Standing};
use super::{COLUMNS, STACK_COLUMNS, Store, asset_row, lock, visible};
use crate::error::Result;
use crate::model::{CollectionSummary, Collections, LibraryFilter};

/// All of them, in the order they are listed.
const ALL: [Collection; 15] = [
    Collection::RecentlyAdded,
    Collection::RecentlyEdited,
    Collection::TakenByMe,
    Collection::Videos,
    Collection::LivePhotos,
    Collection::Selfies,
    Collection::Panoramas,
    Collection::Bursts,
    Collection::Screenshots,
    Collection::Raw,
    Collection::Documents,
    Collection::Receipts,
    Collection::Handwriting,
    Collection::Illustrations,
    Collection::QrCodes,
];

/// What an asset is besides its kind, as bits of `traits` in the store.
pub(crate) struct Trait;

impl Trait {
    /// Its contributor took it with a camera.
    pub(super) const TAKEN_BY_CONTRIBUTOR: u32 = 1;
    const SELFIE: u32 = 1 << 1;
    const PANORAMA: u32 = 1 << 2;
    const SCREENSHOT: u32 = 1 << 3;
    /// It has a camera RAW file.
    pub const RAW: u32 = 1 << 4;
    const DOCUMENT: u32 = 1 << 5;
    const RECEIPT: u32 = 1 << 6;
    const HANDWRITING: u32 = 1 << 7;
    const ILLUSTRATION: u32 = 1 << 8;
    /// It shows a QR code.
    pub const QR_CODE: u32 = 1 << 9;

    pub const fn of_content(content: PhotoContent) -> u32 {
        match content {
            PhotoContent::Document => Self::DOCUMENT,
            PhotoContent::Receipt => Self::RECEIPT,
            PhotoContent::Handwriting => Self::HANDWRITING,
            PhotoContent::Illustration => Self::ILLUSTRATION,
        }
    }

    pub(super) fn of(asset: &AssetSummary) -> u32 {
        let has_raw = asset
            .resources
            .iter()
            .any(|file| file.camera_raw && matches!(file.role, ResourceRole::Photo | ResourceRole::AlternatePhoto));
        [
            (Self::TAKEN_BY_CONTRIBUTOR, asset.taken_by_contributor),
            (Self::SELFIE, asset.traits.selfie),
            (Self::PANORAMA, asset.traits.panorama),
            (Self::SCREENSHOT, asset.traits.screenshot),
            (Self::RAW, has_raw),
            (Self::DOCUMENT, asset.traits.document),
            (Self::RECEIPT, asset.traits.receipt),
            (Self::HANDWRITING, asset.traits.handwriting),
            (Self::ILLUSTRATION, asset.traits.illustration),
            (Self::QR_CODE, asset.traits.qr_code),
        ]
        .into_iter()
        .fold(0, |bits, (bit, is_set)| if is_set { bits | bit } else { bits })
    }
}

/// Whether the asset `x` belongs to a collection, as an SQL condition that may be null for no.
pub(super) fn fits(collection: Collection, x: &str, now: i64) -> String {
    const DAY: i64 = 24 * 3600;
    // From midnight in UTC on, so a list and its cover agree throughout the day.
    let recent_since = now - now.rem_euclid(DAY) - 30 * DAY;
    let has = |bit: u32| format!("{x}.traits & {bit} != 0");
    match collection {
        Collection::RecentlyAdded => format!("{x}.uploaded_at >= {recent_since}"),
        Collection::RecentlyEdited => format!("{x}.own_edit_at >= {recent_since}"),
        Collection::TakenByMe => format!(
            "{} AND {x}.owner_id = (SELECT m.user_id FROM library_members m JOIN libraries l ON l.id = m.library_id
                WHERE l.kind = 'personal')",
            has(Trait::TAKEN_BY_CONTRIBUTOR)
        ),
        Collection::Videos => format!("{x}.is_video = 1"),
        Collection::LivePhotos => format!("{x}.live_video_id IS NOT NULL AND {x}.edit IS NULL"),
        Collection::Selfies => has(Trait::SELFIE),
        Collection::Panoramas => has(Trait::PANORAMA),
        Collection::Bursts => format!("{x}.stack_id IN (SELECT id FROM stacks WHERE kind = 'burst')"),
        Collection::Screenshots => has(Trait::SCREENSHOT),
        Collection::Raw => has(Trait::RAW),
        Collection::Documents => has(Trait::DOCUMENT),
        Collection::Receipts => has(Trait::RECEIPT),
        Collection::Handwriting => has(Trait::HANDWRITING),
        Collection::Illustrations => has(Trait::ILLUSTRATION),
        Collection::QrCodes => has(Trait::QR_CODE),
    }
}

/// The column that says where the timeline of a collection places its assets, unless that is when they were taken.
pub(super) fn placed(collection: Collection) -> Option<&'static str> {
    match collection {
        Collection::RecentlyAdded => Some("a.uploaded_at"),
        Collection::RecentlyEdited => Some("a.own_edit_at"),
        _ => None,
    }
}

/// To which of [`ALL`] the asset `x` belongs, as an SQL expression with a bit for each.
fn bits(x: &str, now: i64) -> String {
    let bit = |(index, collection): (usize, Collection)| format!("(({}) IS TRUE) << {index}", fits(collection, x, now));
    format!("({})", ALL.into_iter().enumerate().map(bit).collect::<Vec<_>>().join(") | ("))
}

/// Whether nobody has said of some asset what it is.
const UNTOLD: &str = "EXISTS (SELECT 1 FROM assets WHERE traits IS NULL AND library_id IS NOT NULL)";

/// What a collection holds so far.
#[derive(Clone, Copy, Default)]
struct Held {
    count: u32,
    /// Where its timeline places its first asset, with the key.
    first: Option<(i64, i64)>,
}

/// An asset as the collections see it.
struct Seen {
    key: i64,
    bits: u32,
    /// Where each of [`ALL`] places it.
    placed: [i64; ALL.len()],
}

/// Counts `seen` in the collections among `bits`.
fn hold(held: &mut [Held; ALL.len()], bits: u32, seen: &Seen) {
    for (index, held) in held.iter_mut().enumerate().filter(|(index, _)| bits & (1 << index) != 0) {
        held.count += 1;
        held.first = held.first.max(Some((seen.placed[index], seen.key)));
    }
}

impl Store {
    /// The collections of what the timeline shows from the libraries the filter lets through, as their own timelines have
    /// them. Takes a moment in a large library.
    pub fn collections(&self, filter: LibraryFilter, now: i64) -> Result<Collections> {
        let mut connection = lock(&self.slow_reader);
        let transaction = connection.transaction()?;
        let sql = format!("SELECT {UNTOLD}, tells_collections, tells_contents, is_complete FROM sync_state");
        let (is_untold, is_told, tells_contents, is_complete) =
            transaction.query_row(&sql, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
        let all = if is_untold { None } else { Some(gather(&transaction, filter, now)?) };
        Ok(Collections { all, is_told, tells_contents, is_complete })
    }

    /// Whether it is known of every asset to which collections it belongs, and if so, whether the server recognises what
    /// photos show, as far as it has told.
    pub fn knows_collections(&self) -> Result<Option<bool>> {
        let connection = lock(&self.reader);
        let sql = format!("SELECT iif({UNTOLD}, NULL, tells_contents) FROM sync_state");
        Ok(connection.query_row(&sql, [], |row| row.get(0))?)
    }

    /// Whether there are assets a resync would tell more of, if the server does, and none is under way.
    pub fn lacks_traits(&self) -> Result<bool> {
        let connection = lock(&self.reader);
        Ok(connection.query_row(&format!("SELECT NOT resyncing AND {UNTOLD} FROM sync_state"), [], |row| row.get(0))?)
    }

    /// Notes whether the server tells what [`Store::lacks_traits`] looks for.
    pub fn set_tells_collections(&self, tells: bool) -> Result<()> {
        lock(&self.writer).execute("UPDATE sync_state SET tells_collections = ?1", [tells])?;
        Ok(())
    }
}

/// Goes through everything once: to read the timelines of all collections takes several times as long.
fn gather(connection: &Connection, filter: LibraryFilter, now: i64) -> Result<Vec<CollectionSummary>> {
    let copies = if filter == LibraryFilter::All { shared_copies(connection, now)? } else { HashMap::new() };
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS}, {STACK_COLUMNS}, {bits}, a.uploaded_at, a.own_edit_at FROM assets a WHERE {visible} {libraries}",
        bits = bits("a", now),
        visible = visible("a"),
        libraries = filter.clause(),
    ))?;
    let mut held = [Held::default(); ALL.len()];
    let mut stacks: HashMap<Group, Vec<(Rank, Seen)>> = HashMap::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let asset = asset_row(row)?;
        let (added, edited): (i64, Option<i64>) = (row.get(NEXT_COLUMN + 1)?, row.get(NEXT_COLUMN + 2)?);
        let seen = Seen {
            key: asset.key,
            // A personal copy steps back in each collection that has the shared one.
            bits: row.get::<_, u32>(NEXT_COLUMN)? & !copies.get(&asset.key).unwrap_or(&0),
            placed: ALL.map(|collection| match collection {
                Collection::RecentlyAdded => added,
                Collection::RecentlyEdited => edited.unwrap_or_default(),
                _ => asset.local_time,
            }),
        };
        match Standing::read(row, &asset)? {
            Some(standing) => {
                let (group, rank) = standing.ranked();
                match stacks.entry(group) {
                    Entry::Occupied(mut entry) => entry.get_mut().push((rank, seen)),
                    Entry::Vacant(entry) => drop(entry.insert(vec![(rank, seen)])),
                }
            }
            None => hold(&mut held, seen.bits, &seen),
        }
    }
    for mut members in stacks.into_values() {
        members.sort_unstable_by(|(one, _), (other, _)| one.cmp(other));
        let mut counted = 0;
        for (_, seen) in &members {
            hold(&mut held, seen.bits & !counted, seen);
            counted |= seen.bits;
        }
    }
    let summary = |(collection, Held { count, first }): (Collection, Held)| {
        first.map(|(_, cover)| CollectionSummary { collection, count, cover })
    };
    Ok(ALL.into_iter().zip(held).filter_map(summary).collect())
}

/// By the key of each personal asset of which the shared library shows a copy, the collections that copy belongs to.
fn shared_copies(connection: &Connection, now: i64) -> Result<HashMap<i64, u32>> {
    // Begins with the few files that are there twice.
    let mut statement = connection.prepare_cached(&format!(
        "SELECT a.key, {bits} FROM (SELECT sha256 FROM resources GROUP BY sha256 HAVING COUNT(*) > 1) d
         CROSS JOIN resources p ON p.sha256 = d.sha256
         CROSS JOIN assets a ON a.id = p.asset_id AND a.primary_resource_id = p.id
         CROSS JOIN resources r ON r.sha256 = d.sha256
         CROSS JOIN assets s ON s.id = r.asset_id
         WHERE a.library_id IN (SELECT id FROM libraries WHERE kind = 'personal')
            AND s.library_id IN (SELECT id FROM libraries WHERE kind = 'shared') AND {visible}",
        bits = bits("s", now),
        visible = visible("s"),
    ))?;
    let mut copies = HashMap::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        *copies.entry(row.get(0)?).or_insert(0) |= row.get::<_, u32>(1)?;
    }
    Ok(copies)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::{Map, Value, json};
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    use uuid::Uuid;

    use super::*;
    use crate::changes::{Change, EditRequest};
    use crate::model::{Scope, collection_key, collection_with};
    use crate::store::mirror::tests::Household;

    const FILTERS: [LibraryFilter; 3] = [LibraryFilter::All, LibraryFilter::Personal, LibraryFilter::Shared];
    /// Midnight in UTC, which what is recent goes by, and an hour later.
    const MIDNIGHT: i64 = 1_798_243_200;
    const NOW: i64 = MIDNIGHT + 3600;

    fn moment(seconds: i64) -> String {
        OffsetDateTime::from_unix_timestamp(seconds).expect("a moment").format(&Rfc3339).expect("text")
    }

    fn turned() -> Value {
        json!(elea_editing::Settings::turned_by(None, 1))
    }

    impl Household {
        /// As [`Household::asset`], from a server that knows collections, with other fields.
        pub fn told(&self, id: Uuid, shared: bool, fields: Value) -> Value {
            let mut asset = self.asset(id, shared, self.anna);
            asset["takenByContributor"] = json!(false);
            let Value::Object(fields) = fields else { panic!("fields") };
            for (name, value) in fields {
                asset[name] = value;
            }
            asset
        }

        /// Syncs such an asset and returns its key.
        pub fn tell(&self, fields: Value) -> i64 {
            let id = Uuid::now_v7();
            self.sync(&json!({ "assets": [self.told(id, false, fields)] }));
            self.key(id)
        }

        pub fn keys_in(&self, collection: Collection, filter: LibraryFilter) -> Vec<i64> {
            let rows = self.store.timeline(&Scope::Collection(collection), filter, NOW).expect("timeline");
            rows.iter().map(|row| row.key).collect()
        }

        pub fn in_all(&self, collection: Collection) -> Vec<i64> {
            self.keys_in(collection, LibraryFilter::All)
        }

        /// The list says of every collection what its timeline shows, and leaves out the empty ones.
        pub fn assert_agrees(&self) {
            for filter in FILTERS {
                let expected = ALL.into_iter().filter_map(|collection| {
                    let keys = self.keys_in(collection, filter);
                    let count = u32::try_from(keys.len()).expect("few");
                    keys.first().map(|&cover| CollectionSummary { collection, count, cover })
                });
                let listed = self.store.collections(filter, NOW).expect("collections").all;
                assert_eq!(listed, Some(expected.collect()), "{filter:?}");
            }
        }
    }

    /// See `Collection` in `crates/protocol`.
    #[derive(Deserialize)]
    struct Cases {
        assets: Vec<CaseAsset>,
        stacks: Vec<CaseStack>,
        shown: Vec<CaseShown>,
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
        edited: Map<String, Value>,
    }

    #[derive(Deserialize)]
    struct CaseStack {
        name: String,
        kind: String,
        key: String,
    }

    #[derive(Deserialize)]
    struct CaseShown {
        scope: String,
        collection: String,
        assets: Vec<String>,
    }

    #[test]
    fn each_shows_what_it_does_on_the_server() {
        let cases: Cases =
            serde_json::from_str(include_str!("../../../protocol/collection-cases.json")).expect("the cases");
        let home = Household::new();
        let ids: Vec<Uuid> = cases.assets.iter().map(|_| Uuid::now_v7()).collect();
        let stacks: HashMap<&str, Uuid> =
            cases.stacks.iter().map(|stack| (stack.name.as_str(), Uuid::now_v7())).collect();
        let is_shared = |asset: &CaseAsset| asset.library.as_deref() == Some("shared");
        let assets = ids.iter().zip(&cases.assets).map(|(&id, asset)| {
            let has = |name: &str| asset.traits.iter().any(|of_it| of_it == name);
            let own_edit_at = asset.edited.get("anna").map(|made| moment(MIDNIGHT + made.as_i64().expect("seconds")));
            let file = Uuid::now_v7();
            home.told(
                id,
                is_shared(asset),
                json!({
                    "contributorId": if asset.by.as_deref() == Some("ben") { home.ben } else { home.anna },
                    "kind": if asset.video { "video" } else { "image" },
                    "capture": { "local": format!("{}T12:00:00.000000000", asset.taken), "offsetSeconds": null, "source": "local" },
                    "takenByContributor": asset.taken_by_contributor,
                    "traits": {
                        "selfie": has("selfie"), "panorama": has("panorama"), "screenshot": has("screenshot"),
                        "document": has("document"), "receipt": has("receipt"), "handwriting": has("handwriting"),
                        "illustration": has("illustration"), "qrCode": has("qrCode"),
                    },
                    "livePhoto": has("live"),
                    "archived": asset.archived,
                    "trashedAt": asset.trashed.then_some("2024-06-02T00:00:00Z"),
                    "stackId": asset.stack.as_deref().map(|stack| stacks[stack]),
                    "createdAt": moment(MIDNIGHT + asset.added.unwrap_or(-400 * 86_400)),
                    "ownEditAt": own_edit_at,
                    "edit": (!asset.edited.is_empty())
                        .then(|| json!({ "settings": turned(), "state": "pending", "rendering": null })),
                    "primaryResourceId": file,
                    "resources": [{
                        "id": file, "role": "photo", "sha256": format!("{:064x}", asset.file), "size": 1,
                        "originalFilename": null, "mimeType": null, "width": null, "height": null, "durationMs": null,
                        "cameraRaw": has("raw"), "createdAt": "2024-06-01T00:00:00Z",
                    }],
                }),
            )
        });
        let rows = cases.stacks.iter().map(|stack| {
            let key = cases.assets.iter().position(|asset| asset.name == stack.key).expect("the key photo");
            let mut row = home.stack(stacks[stack.name.as_str()], is_shared(&cases.assets[key]), ids[key]);
            row["kind"] = json!(stack.kind);
            row
        });
        home.sync(&json!({ "assets": assets.collect::<Vec<_>>(), "stacks": rows.collect::<Vec<_>>() }));

        assert_eq!(cases.shown.len(), ALL.len() * FILTERS.len());
        for CaseShown { scope, collection, assets } in &cases.shown {
            let filter = match scope.as_str() {
                "all" => LibraryFilter::All,
                "personal" => LibraryFilter::Personal,
                "shared" => LibraryFilter::Shared,
                other => panic!("the scope {other}"),
            };
            let shown = home.keys_in(collection_with(collection).expect("a collection"), filter);
            let position = |key: &i64| ids.iter().position(|&id| home.key(id) == *key).expect("one of them");
            let names: Vec<&String> = shown.iter().map(|key| &cases.assets[position(key)].name).collect();
            assert_eq!(names, assets.iter().collect::<Vec<_>>(), "{collection} of {scope}");
        }
        home.assert_agrees();
    }

    /// Numbers that are the same in every run.
    struct Dice(u64);

    impl Dice {
        /// Below `sides`.
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % sides
        }

        fn one_in(&mut self, sides: u64) -> bool {
            self.roll(sides) == 0
        }

        fn days_ago(&mut self) -> String {
            moment(MIDNIGHT - i64::try_from(self.roll(60)).expect("small") * 86_400)
        }
    }

    #[test]
    fn the_list_agrees_with_the_timelines_whatever_a_library_holds() {
        let mut dice = Dice(7);
        for _ in 0..20 {
            let home = Household::new();
            let stacks: Vec<(Uuid, bool)> = (0..6).map(|_| (Uuid::now_v7(), dice.one_in(2))).collect();
            let ids: Vec<Uuid> = (0..60).map(|_| Uuid::now_v7()).collect();
            let mut assets = Vec::new();
            for &id in &ids {
                let stack = usize::try_from(dice.roll(24)).ok().and_then(|stack| stacks.get(stack));
                let shared = stack.map_or_else(|| dice.one_in(2), |&(_, shared)| shared);
                let edited = dice.one_in(3);
                let mut asset = home.told(
                    id,
                    shared,
                    json!({
                        "contributorId": if dice.one_in(2) { home.ben } else { home.anna },
                        "kind": if dice.one_in(5) { "video" } else { "image" },
                        "capture": {
                            "local": format!("2024-05-0{}T12:00:00.000000000", 1 + dice.roll(3)), "offsetSeconds": null,
                            "source": "local",
                        },
                        "takenByContributor": dice.one_in(2),
                        "traits": {
                            "selfie": dice.one_in(2), "panorama": dice.one_in(2), "screenshot": dice.one_in(2),
                            "document": dice.one_in(3), "receipt": dice.one_in(3), "handwriting": dice.one_in(3),
                            "illustration": dice.one_in(3), "qrCode": dice.one_in(3),
                        },
                        "livePhoto": dice.one_in(2),
                        "archived": dice.one_in(8),
                        "trashedAt": dice.one_in(8).then_some("2024-06-02T00:00:00Z"),
                        "stackId": stack.map(|(id, _)| id),
                        "createdAt": dice.days_ago(),
                        "ownEditAt": edited.then(|| dice.days_ago()),
                        "edit": edited.then(|| json!({ "settings": turned(), "state": "pending", "rendering": null })),
                    }),
                );
                Household::set_file(&mut asset, &format!("{:064x}", dice.roll(30)));
                asset["resources"][0]["cameraRaw"] = json!(dice.one_in(4));
                assets.push(asset);
            }
            let rows = stacks.iter().map(|&(id, shared)| {
                let mut stack = home.stack(id, shared, ids[usize::try_from(dice.roll(60)).expect("small")]);
                stack["kind"] = json!(if dice.one_in(2) { "burst" } else { "bracket" });
                stack
            });
            home.sync(&json!({ "stacks": rows.collect::<Vec<_>>(), "assets": assets }));
            home.assert_agrees();
        }
    }

    #[test]
    fn an_empty_library_has_no_collections() {
        let home = Household::new();
        let none = Collections { all: Some(Vec::new()), is_told: None, tells_contents: false, is_complete: true };
        assert_eq!(home.store.collections(LibraryFilter::All, NOW).expect("collections"), none);
        assert!(!home.store.lacks_traits().expect("traits"), "so there is nothing to ask the server");
    }

    #[test]
    fn recent_ones_are_placed_by_when_they_were_added_or_edited() {
        let home = Household::new();
        let (taken, added, edited) = (MIDNIGHT - 400 * 86_400, MIDNIGHT - 86_400, MIDNIGHT - 3 * 86_400);
        home.tell(json!({
            "capture": { "local": moment(taken).replace('Z', ".000000000"), "offsetSeconds": 7200, "source": "local" },
            "createdAt": moment(added), "ownEditAt": moment(edited), "takenByContributor": true,
            "edit": { "settings": turned(), "state": "pending", "rendering": null },
        }));
        for (collection, placed) in
            [(Collection::RecentlyAdded, added), (Collection::RecentlyEdited, edited), (Collection::TakenByMe, taken)]
        {
            let rows = home.store.timeline(&Scope::Collection(collection), LibraryFilter::All, NOW).expect("timeline");
            assert_eq!((rows[0].placed_time, rows[0].local_time), (placed, taken), "{collection:?}");
        }
    }

    #[test]
    fn a_stack_opens_with_what_fits_of_it() {
        let home = Household::new();
        let ids: [Uuid; 3] = std::array::from_fn(|_| Uuid::now_v7());
        let stack = Uuid::now_v7();
        let assets = [false, true, true].iter().zip(ids).enumerate().map(|(second, (selfie, id))| {
            let capture =
                json!({ "local": format!("2024-05-01T12:00:0{second}.000000000"), "offsetSeconds": null, "source": "local" });
            home.told(id, false, json!({ "stackId": stack, "traits": { "selfie": selfie }, "capture": capture }))
        });
        home.sync(&json!({ "assets": assets.collect::<Vec<_>>(), "stacks": [home.stack(stack, false, ids[0])] }));
        let [_, first, second] = ids.map(|id| home.key(id));
        let scope = Scope::Collection(Collection::Selfies);
        let shown = home.store.timeline(&scope, LibraryFilter::All, NOW).expect("timeline");
        assert_eq!(shown.iter().map(|row| (row.key, row.stack)).collect::<Vec<_>>(), [(first, 2)]);
        let members = home.store.stack(&scope, LibraryFilter::All, first, NOW).expect("stack");
        let members: Vec<_> = members.iter().map(|member| (member.asset.key, member.is_key)).collect();
        assert_eq!(members, [(first, false), (second, false)]);
        assert_eq!(home.store.with_stacks(&scope, LibraryFilter::All, &[first], NOW).expect("all"), [first, second]);
    }

    /// Turns photos as the user does, now.
    fn turn(home: &Household, keys: &[i64]) -> Vec<crate::changes::EditUndo> {
        let next = |edit: Option<&elea_editing::Settings>, _: bool| {
            (elea_editing::Settings::turned_by(edit, 1), EditRequest::Turn { quarters: 1 })
        };
        home.store.enqueue_edits(keys, 1000, next).expect("turn")
    }

    #[test]
    fn an_edit_counts_at_once_and_no_longer_when_it_is_taken_back() {
        let home = Household::new();
        let now = jiff::Timestamp::now().as_second();
        let edited = |ago: i64| {
            let edit = json!({ "settings": turned(), "state": "pending", "rendering": null });
            json!({ "edit": edit, "ownEditAt": moment(now - ago * 86_400) })
        };
        let [never, before, lately] = [json!({}), edited(40), edited(3)].map(|fields| home.tell(fields));
        let shown = || -> Vec<i64> {
            let scope = Scope::Collection(Collection::RecentlyEdited);
            let rows = home.store.timeline(&scope, LibraryFilter::All, now).expect("timeline");
            rows.iter().map(|row| row.key).collect()
        };
        assert_eq!(shown(), [lately]);

        let first = turn(&home, &[never, before]);
        assert_eq!(shown(), [before, never, lately], "both were just now");
        let second = turn(&home, &[never]);
        home.store.undo_edits(second).expect("undo");
        assert!(shown().contains(&never), "the first edit still counts");
        home.sync(&json!({}));
        assert!(shown().contains(&never), "also when it is applied again over what the server has");

        let reset = |_: Option<&elea_editing::Settings>, _: bool| (None, EditRequest::Reset);
        home.store.enqueue_edits(&[lately], 1000, reset).expect("reset");
        assert_eq!(shown(), [before, never], "shows its file again");
        home.store.undo_edits(first).expect("undo");
        assert_eq!(shown(), Vec::<i64>::new(), "the edit of one is the one from before again, the other has none");
    }

    #[test]
    fn a_photo_that_shows_the_same_was_not_edited_again() {
        let home = Household::new();
        let edit = json!({ "settings": turned(), "state": "pending", "rendering": null });
        let photos = [json!({ "edit": edit, "ownEditAt": moment(MIDNIGHT - 40 * 86_400) }), json!({})];
        let [same, other] = photos.map(|fields| home.tell(fields));
        let alike = |_: Option<&elea_editing::Settings>, _: bool| {
            let shown = elea_editing::Settings::turned_by(None, 1);
            (shown, EditRequest::Turn { quarters: 1 })
        };
        home.store.enqueue_edits(&[same, other], 1000, alike).expect("edit");
        assert_eq!(home.in_all(Collection::RecentlyEdited), [other]);
    }

    #[test]
    fn a_refused_edit_leaves_when_the_user_last_made_one() {
        let home = Household::new();
        let edit = json!({ "settings": turned(), "state": "pending", "rendering": null });
        let own = MIDNIGHT - 3 * 86_400;
        let key = home.tell(json!({ "edit": edit, "ownEditAt": moment(own) }));
        let placed = || {
            let scope = Scope::Collection(Collection::RecentlyEdited);
            home.store.timeline(&scope, LibraryFilter::All, NOW).expect("timeline")[0].placed_time
        };
        turn(&home, &[key]);
        assert_ne!(placed(), own);
        let (id, _) = home.store.next_change().expect("next").expect("queued");
        home.store.reject(id).expect("reject");
        assert_eq!(placed(), own);
    }

    #[test]
    fn what_waits_for_the_server_counts_as_it_shows_here() {
        let home = Household::new();
        let selfie = json!({ "selfie": true });
        let hidden = home.tell(json!({ "traits": selfie }));
        let live = home.tell(json!({ "traits": selfie, "livePhoto": true }));
        let stack = Uuid::now_v7();
        let burst = [json!({ "stackId": stack }), json!({ "stackId": stack })].map(|fields| home.tell(fields));
        home.sync(&json!({ "stacks": [home.stack(stack, false, home.id(burst[0]))] }));
        let queue = |change: Change| home.store.enqueue(&[change]).expect("queue");

        queue(Change::Archive { ids: vec![home.id(hidden).to_string()], archived: true });
        assert_eq!(home.in_all(Collection::Selfies), [live]);
        queue(Change::KeyPhoto { id: home.id(burst[1]).to_string() });
        assert_eq!(home.in_all(Collection::Bursts), [burst[1]]);
        assert_eq!(home.in_all(Collection::LivePhotos), [live]);
        turn(&home, &[live]);
        assert_eq!(home.in_all(Collection::LivePhotos), Vec::<i64>::new(), "one with an edit stands still");
        home.assert_agrees();

        queue(Change::Delete { ids: vec![home.id(live).to_string()] });
        assert_eq!(home.in_all(Collection::Selfies), Vec::<i64>::new());
        let last = lock(&home.store.reader).query_row("SELECT max(id) FROM changes", [], |row| row.get(0));
        home.store.reject(last.expect("the deletion")).expect("reject");
        assert_eq!(home.in_all(Collection::Selfies), [live], "it comes back as what it was");
        home.assert_agrees();
    }

    #[test]
    fn nothing_is_said_as_long_as_a_photo_came_from_a_server_without_collections() {
        let home = Household::new();
        home.tell(json!({ "traits": { "selfie": true } }));
        let (id, _) = home.add(false, home.anna);
        let list = || home.store.collections(LibraryFilter::All, NOW).expect("collections");
        assert_eq!(list(), Collections { all: None, is_told: None, tells_contents: false, is_complete: true });
        assert!(home.store.lacks_traits().expect("traits"));
        home.store.set_tells_collections(false).expect("note");
        assert_eq!(list(), Collections { all: None, is_told: Some(false), tells_contents: false, is_complete: true });

        home.store.set_tells_collections(true).expect("note");
        home.store.begin_resync().expect("resync");
        assert!(!home.store.lacks_traits().expect("traits"), "one is under way");
        assert_eq!(list(), Collections { all: None, is_told: Some(true), tells_contents: false, is_complete: false });
        home.sync(&json!({ "assets": [home.told(id, false, json!({}))] }));
        assert_eq!(list().is_told, Some(true));
        home.assert_agrees();

        home.store.clear().expect("clear");
        assert_eq!(
            list(),
            Collections { all: Some(Vec::new()), is_told: None, tells_contents: false, is_complete: false },
            "another server may be next"
        );
    }

    #[test]
    fn every_collection_is_listed_and_known_by_its_key() {
        for collection in ALL {
            assert_eq!(collection_with(&collection_key(collection)), Some(collection));
        }
        assert_eq!(collection_key(Collection::LivePhotos), "livePhotos");
        assert_eq!((collection_with("pets"), collection_with("")), (None, None));
    }
}
