//! Collections: photos and videos listed by what they are, when they arrived and who took or edited them.
//!
//! Each is one condition on an asset, so the timeline, the search and smart albums mean the same by it.

use base64ct::{Base64, Encoding};
use elea_protocol::{Collection, CollectionSummary, TimelineOrder, TimelineScope, TimelineView};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use rusqlite::{Connection, OptionalExtension, named_params};
use time::OffsetDateTime;
use uuid::Uuid;

use super::assets::optional_time;
use super::counted::Counted;
use super::edits;
use super::sight::Libraries;
use super::timeline::{Filter, Placing, placing, shown};
use super::uuid;

const DAY: i64 = 86_400;
/// How far back what was added or edited last goes.
const RECENT: i64 = 30 * DAY;

/// Every collection in the order they are listed.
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

/// A collection as `user` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Members {
    collection: Collection,
    user: Uuid,
    /// From when on something counts as recent: midnight in UTC, so a list and its cover agree throughout the day.
    since: i64,
}

/// The collections as `user` has them in a scope: counting them all takes longer than the timeline does.
pub type Lists = Counted<(Uuid, TimelineScope), Vec<CollectionSummary>>;

impl Members {
    pub fn of(collection: Collection, user: Uuid) -> Self {
        Self::on(collection, user, today())
    }

    pub(super) fn on(collection: Collection, user: Uuid, today: Date) -> Self {
        let midnight = today.duration_since(Date::constant(1970, 1, 1)).as_secs();
        Self { collection, user, since: midnight - RECENT }
    }

    /// The condition on asset `x`, which may come with a leading `+`. It needs no parameters: what is written into it is
    /// an id and a time.
    pub(super) fn takes_in(&self, x: &str) -> String {
        let is = |kind| has_trait(x, kind);
        match self.collection {
            Collection::RecentlyAdded => format!("{x}.created_at >= {}", self.since),
            Collection::RecentlyEdited => format!(
                "{x}.id IN (SELECT h.asset_id FROM edit_history h JOIN edits e ON e.asset_id = h.asset_id \
                   WHERE {} AND h.created_at >= {})",
                own_edits(self.user),
                self.since,
            ),
            Collection::TakenByMe => format!("{x}.contributor_id = '{}' AND {}", self.user, own_photo(x)),
            Collection::Videos => format!("{x}.kind = 'video'"),
            Collection::LivePhotos => {
                format!("{} AND {x}.id NOT IN (SELECT asset_id FROM edits WHERE rendering_id IS NOT NULL)", is("live"))
            }
            Collection::Selfies => is("selfie"),
            Collection::Panoramas => is("panorama"),
            Collection::Bursts => format!("{x}.stack_id IN (SELECT id FROM stacks WHERE kind = 'burst')"),
            Collection::Screenshots => is("screenshot"),
            Collection::Raw => is("raw"),
            Collection::Documents => is("document"),
            Collection::Receipts => is("receipt"),
            Collection::Handwriting => is("handwriting"),
            Collection::Illustrations => is("illustration"),
            Collection::QrCodes => is("qr_code"),
        }
    }

    /// What the timeline of the collection goes by, if not by what is asked for.
    pub(super) fn order(&self) -> Option<Order> {
        match self.collection {
            Collection::RecentlyAdded => Some(Order::Added),
            Collection::RecentlyEdited => Some(Order::Edited(format!("({})", last_own_edit("a.id", self.user)))),
            _ => None,
        }
    }
}

fn has_trait(x: &str, kind: &str) -> String {
    format!("{x}.id IN (SELECT asset_id FROM asset_traits WHERE trait = '{kind}')")
}

/// Whether the contributor of asset `x` took it with a camera.
pub(super) fn own_photo(x: &str) -> String {
    format!("{x}.camera_photo = 1 AND {x}.guest_name IS NULL AND NOT {}", has_trait(x, "taken_over"))
}

/// The order of what was added or edited last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Order {
    Added,
    /// When the user last edited asset `a`.
    Edited(String),
}

/// Which entries `h` of the history are edits by `user` that still count. Going back to the file or another edit, and
/// taking over the edit of a duplicate is not editing.
fn own_edits(user: Uuid) -> String {
    format!("h.user_id = '{user}' AND NOT h.undone AND h.action NOT IN ('reset', 'undone', 'takenOver')")
}

/// Asks when `user` last edited the asset. Left to itself SQLite goes through everything the user edited for it.
fn last_own_edit(asset: &str, user: Uuid) -> String {
    format!(
        "SELECT max(h.created_at) FROM edit_history h INDEXED BY edit_history_asset WHERE h.asset_id = {asset} AND {}",
        own_edits(user)
    )
}

/// When `user` last edited the asset, which shows an edit.
pub(super) fn own_edit_at(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Option<OffsetDateTime>> {
    conn.query_row(&last_own_edit("?1", user), [asset.to_string()], |row| optional_time(row, 0))
}

/// The collections of the scope that hold something.
pub fn list(
    conn: &Connection,
    user: Uuid,
    scope: TimelineScope,
    lists: &Lists,
) -> rusqlite::Result<Vec<CollectionSummary>> {
    let today = today();
    lists.get(conn, today, (user, scope), || {
        let libraries = Libraries::of(conn, user, scope)?;
        let mut summaries = Vec::new();
        for collection in ALL {
            summaries.extend(summary(conn, libraries, Members::on(collection, user, today))?);
        }
        Ok(summaries)
    })
}

fn today() -> Date {
    Timestamp::now().to_zoned_datetime(TimeZone::UTC).date()
}

fn summary(conn: &Connection, libraries: Libraries, members: Members) -> rusqlite::Result<Option<CollectionSummary>> {
    let collection = members.collection;
    let shown = shown_of(conn, libraries, &Filter::view(TimelineView::Library, None, None, Some(members)))?;
    Ok(shown.map(|shown| CollectionSummary {
        collection,
        asset_count: shown.count,
        cover_asset_id: shown.cover,
        cover_thumbhash: shown.thumbhash,
    }))
}

/// What a view of the libraries shows in short.
pub(super) struct Shown {
    pub count: u32,
    /// The asset placed last.
    pub cover: Uuid,
    pub thumbhash: Option<String>,
}

/// What the view shows in short, if anything.
pub(super) fn shown_of(conn: &Connection, libraries: Libraries, filter: &Filter) -> rusqlite::Result<Option<Shown>> {
    conn.query_row(
        &summary_sql(filter),
        named_params! {
            ":personal": libraries.personal(),
            ":shared": libraries.shared(),
            ":place": filter.place,
            ":people": filter.people()?,
        },
        |row| {
            Ok(Shown {
                count: row.get(0)?,
                cover: uuid(row, 1)?,
                thumbhash: row.get::<_, Option<Vec<u8>>>(2)?.map(|bytes| Base64::encode_string(&bytes)),
            })
        },
    )
    .optional()
}

pub(super) fn summary_sql(filter: &Filter) -> String {
    let Placing { time: placed, newest_first, index } = placing(filter, TimelineOrder::Captured);
    // What max() finds beside the time is any of those of that time.
    format!(
        "SELECT s.count, a.id, {thumbhash} FROM ( \
           SELECT count(*) AS count, max({placed}) AS newest FROM assets a {index} WHERE {shown}) AS s \
         JOIN assets a {index} ON {placed} = s.newest WHERE {shown} \
         ORDER BY {newest_first} LIMIT 1",
        shown = shown(filter),
        thumbhash = edits::shown!("thumbhash"),
    )
}
