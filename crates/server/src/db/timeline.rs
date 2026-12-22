//! The timeline: the assets a user sees, by month of their local capture date.
//!
//! It leaves out what is in the trash or still missing its primary resource, and shows the library outside the
//! archive, its favourites outside the archive, or the archive. A stack shows as its key asset, or as its earliest
//! asset the timeline would show when the key is left out. In the view of both libraries a personal asset is left out
//! when its primary file is in an asset the shared library shows.

use base64ct::{Base64, Encoding};
use elea_protocol::{
    AssetKind, StackAssets, TimelineAsset, TimelineBucket, TimelineScope, TimelineStack, TimelineView,
};
use rusqlite::{Connection, OptionalExtension, Row, named_params};
use time::{Date, Month};
use uuid::Uuid;

use super::{unsigned, uuid};

/// The libraries a timeline draws from; `None` where the scope leaves one out or the user has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Libraries {
    personal: Option<Uuid>,
    shared: Option<Uuid>,
}

impl Libraries {
    pub fn of(conn: &Connection, user: Uuid, scope: TimelineScope) -> rusqlite::Result<Self> {
        let personal = super::libraries::personal(conn, user)?;
        let shared = conn
            .query_row(
                "SELECT l.id FROM libraries l JOIN library_members m ON m.library_id = l.id \
                 WHERE l.kind = 'shared' AND m.user_id = ?1",
                [user.to_string()],
                |row| uuid(row, 0),
            )
            .optional()?;
        Ok(match scope {
            TimelineScope::All => Self { personal: Some(personal), shared },
            TimelineScope::Personal => Self { personal: Some(personal), shared: None },
            TimelineScope::Shared => Self { personal: None, shared },
        })
    }

    fn personal(self) -> Option<String> {
        self.personal.map(|id| id.to_string())
    }

    fn shared(self) -> Option<String> {
        self.shared.map(|id| id.to_string())
    }
}

/// When an asset is placed in the timeline: its local capture time, else when it arrived. The index
/// `assets_timeline` is on this expression.
const PLACED: &str = "coalesce(a.captured_local, a.created_at)";

/// Whether `view` takes asset `x` in, apart from the trash and its library.
fn in_view(x: &str, view: TimelineView) -> String {
    match view {
        TimelineView::Library => format!("{x}.archived = 0"),
        TimelineView::Favourites => format!("{x}.archived = 0 AND {x}.favourite = 1"),
        TimelineView::Archive => format!("{x}.archived = 1"),
    }
}

/// Whether the timeline would show asset `x` if it were not in a stack. Takes `:personal` and `:shared`.
fn eligible(x: &str, view: TimelineView) -> String {
    format!(
        "{x}.library_id IN (:personal, :shared) AND {x}.primary_resource_id IS NOT NULL \
         AND {x}.trashed_at IS NULL AND {x_view} \
         AND NOT ({x}.library_id IS :personal AND EXISTS (\
           SELECT 1 FROM resources p JOIN resources r ON r.blob_sha256 = p.blob_sha256 \
           JOIN assets s ON s.id = r.asset_id \
           WHERE p.id = {x}.primary_resource_id AND s.library_id IS :shared AND s.primary_resource_id IS NOT NULL \
             AND s.trashed_at IS NULL AND {s_view}))",
        x_view = in_view(x, view),
        s_view = in_view("s", view),
    )
}

/// The order within a stack: by capture time, those without one last. A list of terms, to compare as a row value or
/// to sort by.
fn stack_order(x: &str) -> String {
    format!("{x}.captured_local IS NULL, coalesce({x}.captured_local, 0), coalesce({x}.captured_nanos, 0), {x}.id")
}

/// Whether the timeline shows asset `a`: it is eligible, and no other eligible asset of its stack comes first.
fn shown(view: TimelineView) -> String {
    format!(
        "{a} AND (a.stack_id IS NULL OR NOT EXISTS (\
           SELECT 1 FROM assets o JOIN stacks k ON k.id = o.stack_id \
           WHERE o.stack_id = a.stack_id AND o.id <> a.id AND {o} \
             AND (o.id = k.key_asset_id OR (a.id <> k.key_asset_id AND ({o_order}) < ({a_order})))))",
        a = eligible("a", view),
        o = eligible("o", view),
        o_order = stack_order("o"),
        a_order = stack_order("a"),
    )
}

/// The months with assets, newest first.
pub fn buckets(conn: &Connection, libraries: Libraries, view: TimelineView) -> rusqlite::Result<Vec<TimelineBucket>> {
    let sql = format!(
        "SELECT strftime('%Y-%m', {PLACED}, 'unixepoch') AS month, count(*) FROM assets a WHERE {shown} \
         GROUP BY month ORDER BY month DESC",
        shown = shown(view),
    );
    let mut statement = conn.prepare(&sql)?;
    statement
        .query_map(named_params! { ":personal": libraries.personal(), ":shared": libraries.shared() }, |row| {
            Ok(TimelineBucket { month: row.get(0)?, count: row.get(1)? })
        })?
        .collect()
}

/// The assets of one month, newest first.
pub fn month(
    conn: &Connection,
    libraries: Libraries,
    view: TimelineView,
    year: i32,
    month: Month,
) -> rusqlite::Result<Vec<TimelineAsset>> {
    let from = Date::from_calendar_date(year, month, 1)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?
        .midnight()
        .assume_utc()
        .unix_timestamp();
    let to = from + i64::from(month.length(year)) * 86_400;
    let sql = format!(
        "SELECT {columns} FROM assets a WHERE {PLACED} >= :from AND {PLACED} < :to AND {shown} \
         ORDER BY {PLACED} DESC, coalesce(a.captured_nanos, 0) DESC, a.id DESC",
        columns = columns(view),
        shown = shown(view),
    );
    let mut statement = conn.prepare(&sql)?;
    statement
        .query_map(
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":from": from,
                ":to": to,
            },
            timeline_asset,
        )?
        .collect()
}

/// A stack's assets the timeline would show in `view`, earliest first; `None` when it shows none of them.
pub fn stack(
    conn: &Connection,
    libraries: Libraries,
    view: TimelineView,
    stack: Uuid,
) -> rusqlite::Result<Option<StackAssets>> {
    let key = conn
        .query_row("SELECT key_asset_id FROM stacks WHERE id = ?1", [stack.to_string()], |row| uuid(row, 0))
        .optional()?;
    let Some(key) = key else {
        return Ok(None);
    };
    let sql = format!(
        "SELECT {columns} FROM assets a WHERE a.stack_id = :stack AND {eligible} ORDER BY {order}",
        columns = columns(view),
        eligible = eligible("a", view),
        order = stack_order("a"),
    );
    let mut statement = conn.prepare(&sql)?;
    let assets: Vec<TimelineAsset> = statement
        .query_map(
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":stack": stack.to_string(),
            },
            timeline_asset,
        )?
        .collect::<Result<_, _>>()?;
    Ok((!assets.is_empty()).then_some(StackAssets { id: stack, key_asset_id: key, assets }))
}

/// The columns [`timeline_asset`] reads, for asset `a` in `view`.
fn columns(view: TimelineView) -> String {
    format!(
        "a.id, a.library_id, a.contributor_id, a.kind, a.width, a.height, a.thumbhash, a.captured_local, \
         a.captured_nanos, a.captured_offset, a.capture_source, a.duration_ms, a.favourite, \
         EXISTS (SELECT 1 FROM resources r WHERE r.asset_id = a.id AND r.camera_raw = 1 \
           AND r.role IN ('photo', 'alternate_photo')), \
         a.stack_id, CASE WHEN a.stack_id IS NOT NULL THEN \
           (SELECT count(*) FROM assets o WHERE o.stack_id = a.stack_id AND {o}) END",
        o = eligible("o", view),
    )
}

fn timeline_asset(row: &Row<'_>) -> rusqlite::Result<TimelineAsset> {
    let width: Option<u32> = row.get(4)?;
    let height: Option<u32> = row.get(5)?;
    let thumbhash: Option<Vec<u8>> = row.get(6)?;
    let stack = match row.get::<_, Option<String>>(14)? {
        Some(_) => Some(TimelineStack { id: uuid(row, 14)?, size: row.get(15)? }),
        None => None,
    };
    Ok(TimelineAsset {
        id: uuid(row, 0)?,
        library_id: uuid(row, 1)?,
        contributor_id: uuid(row, 2)?,
        kind: match super::assets::kind(row, 3)? {
            elea_media::MediaKind::Image => AssetKind::Image,
            elea_media::MediaKind::Video => AssetKind::Video,
        },
        aspect_ratio: match (width, height) {
            (Some(width), Some(height)) => f64::from(width) / f64::from(height),
            _ => 1.0,
        },
        thumbhash: thumbhash.map(|bytes| Base64::encode_string(&bytes)),
        capture: super::assets::capture(row, 7)?,
        duration_ms: row.get::<_, Option<i64>>(11)?.map(|value| unsigned(11, value)).transpose()?,
        favourite: row.get(12)?,
        raw: row.get(13)?,
        stack,
    })
}
